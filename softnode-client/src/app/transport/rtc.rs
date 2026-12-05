use std::io;

use futures::channel::{mpsc, oneshot};
use meshtastic_connect::softnode_signaling::{Description, Identity};
use prost::Message;

use super::{Event, Link, emit, subscription};

pub(in crate::app) fn connect(
    seed: &str,
    server: String,
    after: u64,
    ctx: egui::Context,
) -> io::Result<(Link, oneshot::Sender<String>)> {
    let identity = Identity::from_seed(seed)?;
    let (answer, response) = oneshot::channel();
    let (requests, commands) = mpsc::channel(8);
    let (mut output, events) = mpsc::channel(256);
    let run = async move {
        let result = exchange(
            identity,
            server,
            after,
            &ctx,
            &mut output,
            response,
            commands,
        )
        .await;
        let message = result.map_or_else(|error| error.to_string(), |()| "Disconnected".into());
        let _ = emit(&mut output, Event::Status(message), &ctx);
    };
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(run);
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        if let Ok(runtime) = runtime {
            runtime.block_on(run);
        }
    });
    Ok((
        Link {
            requests,
            events,
            #[cfg(unix)]
            can_send: false,
        },
        answer,
    ))
}

#[cfg(not(target_arch = "wasm32"))]
async fn exchange(
    identity: Identity,
    server: String,
    after: u64,
    ctx: &egui::Context,
    output: &mut mpsc::Sender<Event>,
    response: oneshot::Receiver<String>,
    mut commands: mpsc::Receiver<meshtastic_connect::softnode::Request>,
) -> io::Result<()> {
    use futures::{SinkExt, StreamExt};
    use meshtastic_connect::{
        softnode::{MAX_MESSAGE_SIZE, Reply},
        softnode_rtc,
    };
    use webrtc::{data_channel::DataChannelEvent, peer_connection::PeerConnection};

    let mut peer = softnode_rtc::open().await?;
    let result = async {
        let channel = peer.connection.create_data_channel("softnode-v1", None)
            .await.map_err(io::Error::other)?;
        let offer = peer.connection.create_offer(None).await.map_err(io::Error::other)?;
        peer.connection.set_local_description(offer).await.map_err(io::Error::other)?;
        let offer = identity.sign(peer.description().await?, None)?;
        emit(output, Event::Offer(offer.clone()), ctx).map_err(io::Error::other)?;
        let answer = response.await.map_err(io::Error::other)?;
        let answer = Description::verify(&answer, &[server], Some(&offer))?;
        let description = serde_json::from_str(&answer.sdp).map_err(io::Error::other)?;
        peer.connection.set_remote_description(description).await.map_err(io::Error::other)?;
        loop {
            tokio::select! {
                command = commands.next() => {
                    let Some(command) = command else { return Ok(()) };
                    channel.send(command.encode_to_vec().as_slice().into()).await.map_err(io::Error::other)?;
                }
                event = channel.poll() => {
                    match event {
                        Some(DataChannelEvent::OnOpen) => {
                            channel.send(subscription(after).encode_to_vec().as_slice().into())
                                .await.map_err(io::Error::other)?;
                            emit(output, Event::Status("Connected".into()), ctx).map_err(io::Error::other)?;
                        }
                        Some(DataChannelEvent::OnMessage(msg)) if !msg.is_string && msg.data.len() <= MAX_MESSAGE_SIZE => {
                            let reply = Reply::decode(msg.data.as_ref())?;
                            output.send(Event::Reply(reply)).await.map_err(io::Error::other)?;
                            ctx.request_repaint();
                        }
                        Some(DataChannelEvent::OnMessage(_)) => return Err(io::Error::other("invalid data channel message")),
                        None | Some(DataChannelEvent::OnClose) => return Ok(()),
                        _ => {}
                    }
                }
            }
        }
    }.await;
    let _ = peer.connection.close().await;
    result
}

#[cfg(target_arch = "wasm32")]
async fn exchange(
    identity: Identity,
    server: String,
    after: u64,
    ctx: &egui::Context,
    output: &mut mpsc::Sender<Event>,
    response: oneshot::Receiver<String>,
    mut commands: mpsc::Receiver<meshtastic_connect::softnode::Request>,
) -> io::Result<()> {
    use futures::{FutureExt, StreamExt, select_biased};
    use js_sys::{ArrayBuffer, Uint8Array};
    use meshtastic_connect::softnode::{MAX_MESSAGE_SIZE, Reply};
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{
        MessageEvent, RtcDataChannelState, RtcDataChannelType, RtcIceGatheringState,
        RtcPeerConnection, RtcSdpType, RtcSessionDescriptionInit,
    };

    fn js_error(error: JsValue) -> io::Error {
        io::Error::other(format!("{error:?}"))
    }

    let peer = RtcPeerConnection::new().map_err(js_error)?;
    let channel = peer.create_data_channel("softnode-v1");
    channel.set_binary_type(RtcDataChannelType::Arraybuffer);
    let mut events = output.clone();
    let repaint = ctx.clone();
    let receiver = channel.clone();
    let message = Closure::wrap(Box::new(move |event: MessageEvent| {
        let decoded = event
            .data()
            .dyn_into::<ArrayBuffer>()
            .ok()
            .filter(|data| data.byte_length() as usize <= MAX_MESSAGE_SIZE)
            .and_then(|data| Reply::decode(Uint8Array::new(&data).to_vec().as_slice()).ok());
        if let Some(reply) = decoded
            && emit(&mut events, Event::Reply(reply), &repaint).is_ok()
        {
            return;
        }
        receiver.close();
    }) as Box<dyn FnMut(MessageEvent)>);
    channel.set_onmessage(Some(message.as_ref().unchecked_ref()));
    let (mut close_signal, mut close) = mpsc::channel(1);
    let on_close = Closure::wrap(Box::new(move |_: web_sys::Event| {
        let _ = close_signal.try_send(());
    }) as Box<dyn FnMut(web_sys::Event)>);
    channel.set_onclose(Some(on_close.as_ref().unchecked_ref()));

    let result = async {
        let offer = JsFuture::from(peer.create_offer())
            .await
            .map_err(js_error)?;
        JsFuture::from(peer.set_local_description(&offer.unchecked_into()))
            .await
            .map_err(js_error)?;
        for _ in 0..200 {
            if peer.ice_gathering_state() == RtcIceGatheringState::Complete {
                break;
            }
            wasmtimer::tokio::sleep(std::time::Duration::from_millis(50)).await;
        }
        if peer.ice_gathering_state() != RtcIceGatheringState::Complete {
            return Err(io::Error::other("ICE gathering timed out"));
        }
        let sdp = peer
            .local_description()
            .ok_or_else(|| io::Error::other("missing local description"))?
            .sdp();
        let offer = identity.sign(
            serde_json::json!({"type": "offer", "sdp": sdp}).to_string(),
            None,
        )?;
        emit(output, Event::Offer(offer.clone()), ctx).map_err(io::Error::other)?;
        let answer = response.await.map_err(io::Error::other)?;
        let signed = Description::verify(&answer, &[server], Some(&offer))?;
        let value: serde_json::Value = serde_json::from_str(&signed.sdp)?;
        if value.get("type").and_then(|kind| kind.as_str()) != Some("answer") {
            return Err(io::Error::other("expected an answer"));
        }
        let sdp = value
            .get("sdp")
            .and_then(|value| value.as_str())
            .ok_or_else(|| io::Error::other("missing answer SDP"))?;
        let description = RtcSessionDescriptionInit::new(RtcSdpType::Answer);
        description.set_sdp(sdp);
        JsFuture::from(peer.set_remote_description(&description))
            .await
            .map_err(js_error)?;
        for _ in 0..400 {
            if channel.ready_state() == RtcDataChannelState::Open {
                break;
            }
            if channel.ready_state() == RtcDataChannelState::Closed {
                return Err(io::Error::other("data channel closed"));
            }
            wasmtimer::tokio::sleep(std::time::Duration::from_millis(50)).await;
        }
        channel
            .send_with_u8_array(&subscription(after).encode_to_vec())
            .map_err(js_error)?;
        emit(output, Event::Status("Connected".into()), ctx).map_err(io::Error::other)?;
        loop {
            select_biased! {
                _ = close.next().fuse() => break,
                command = commands.next().fuse() => {
                    let Some(command) = command else { break };
                    channel.send_with_u8_array(&command.encode_to_vec()).map_err(js_error)?;
                }
            }
        }
        Ok(())
    }
    .await;
    channel.set_onmessage(None);
    channel.set_onclose(None);
    peer.close();
    result
}
