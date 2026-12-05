use std::{io, sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use futures::{sink, stream};
use meshtastic_connect::{
    softnode::MAX_MESSAGE_SIZE,
    softnode_rtc,
    softnode_signaling::{Description, Identity},
};
use serde::Deserialize;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::{Semaphore, mpsc, watch},
};
use webrtc::{
    data_channel::{DataChannel, DataChannelEvent},
    peer_connection::PeerConnection,
};

use crate::{config::RtcConfig, session, sqlite::SQLite};

#[derive(Deserialize)]
struct AccessConfig {
    rtc: Option<RtcConfig>,
}

pub(crate) async fn run(
    config: RtcConfig,
    path: String,
    journal: SQLite,
    sender: mpsc::Sender<session::SendCommand>,
) -> io::Result<()> {
    let identity = Arc::new(Identity::from_seed(&config.server_seed)?);
    let public_key = identity.public_key();
    println!("Softnode WebRTC public key: {public_key}");
    println!("Paste a signed WebRTC offer on stdin.");
    let (keys, _) = watch::channel(config.clients);
    let mut refresh = tokio::time::interval(Duration::from_secs(1));
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let slots = Arc::new(Semaphore::new(16));

    let mut stdin_open = true;
    loop {
        tokio::select! {
            _ = refresh.tick() => {
                let allowed = tokio::fs::read_to_string(&path).await.ok()
                    .and_then(|input| serde_yaml_ng::from_str::<AccessConfig>(&input).ok())
                    .and_then(|config| config.rtc)
                    .filter(|config| Identity::from_seed(&config.server_seed)
                        .is_ok_and(|identity| identity.public_key() == public_key))
                    .map_or_else(Vec::new, |config| config.clients);
                keys.send_if_modified(|previous| {
                    if *previous == allowed { return false; }
                    *previous = allowed;
                    true
                });
            }
            line = lines.next_line(), if stdin_open => {
                let Some(offer) = line? else { stdin_open = false; continue; };
                match (Description::verify(&offer, &keys.borrow(), None), slots.clone().try_acquire_owned()) {
                    (Ok(verified), Ok(slot)) => {
                        let identity = identity.clone();
                        let allowed = keys.subscribe();
                        let journal = journal.clone();
                        let sender = sender.clone();
                        tokio::spawn(async move {
                            let _slot = slot;
                            if let Err(error) = answer(offer, verified, identity, allowed, journal, sender, |description| println!("{description}")).await {
                                eprintln!("WebRTC session: {error}");
                            }
                        });
                    }
                    (Err(error), _) => eprintln!("WebRTC offer: {error}"),
                    (_, Err(_)) => eprintln!("WebRTC session limit reached"),
                }
            }
        }
    }
}

async fn answer(
    offer: String,
    verified: Description,
    identity: Arc<Identity>,
    mut allowed: watch::Receiver<Vec<String>>,
    journal: SQLite,
    sender: mpsc::Sender<session::SendCommand>,
    emit_answer: impl FnOnce(String),
) -> io::Result<()> {
    let mut peer = softnode_rtc::open().await?;
    let result = async {
        let desc = serde_json::from_str(&verified.sdp).map_err(io::Error::other)?;
        peer.connection
            .set_remote_description(desc)
            .await
            .map_err(io::Error::other)?;
        let answer = peer
            .connection
            .create_answer(None)
            .await
            .map_err(io::Error::other)?;
        peer.connection
            .set_local_description(answer)
            .await
            .map_err(io::Error::other)?;
        emit_answer(identity.sign(peer.description().await?, Some(&offer))?);
        let channel = tokio::time::timeout(Duration::from_secs(90), peer.remote.recv())
            .await
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("peer did not open a data channel"))?;
        if channel.label().await.map_err(io::Error::other)? != "softnode-v1" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown data channel",
            ));
        }
        let input = Box::pin(stream::unfold(channel.clone(), receive));
        let output = Box::pin(sink::unfold(channel, |channel, bytes: Bytes| async move {
            channel
                .send(BytesMut::from(bytes.as_ref()))
                .await
                .map_err(io::Error::other)?;
            Ok(channel)
        }));
        tokio::select! {
            biased;
            _ = async {
                while allowed.borrow_and_update().contains(&verified.key) {
                    if allowed.changed().await.is_err() { break; }
                }
            } => Ok(()),
            result = session::serve(input, output, journal, sender, true, &[]) => result,
        }
    }
    .await;
    let _ = peer.connection.close().await;
    result
}

async fn receive(
    channel: Arc<dyn DataChannel>,
) -> Option<(io::Result<BytesMut>, Arc<dyn DataChannel>)> {
    loop {
        match channel.poll().await? {
            DataChannelEvent::OnMessage(msg)
                if !msg.is_string && msg.data.len() <= MAX_MESSAGE_SIZE =>
            {
                return Some((Ok(msg.data), channel));
            }
            DataChannelEvent::OnMessage(_) | DataChannelEvent::OnClose => return None,
            _ => {}
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    use futures::{SinkExt, StreamExt};
    use meshtastic_connect::{
        meshtastic,
        softnode::{Reply, Request, Subscribe, reply, request},
    };
    use prost::Message;
    use tokio::net::UnixStream;
    use tokio_util::codec::{Decoder, LengthDelimitedCodec};

    use crate::{
        config::{IpcAccess, IpcConfig},
        ipc,
    };
    use tokio::sync::oneshot;

    #[tokio::test]
    async fn web_rtc_revocation_keeps_local_access() {
        tokio::time::timeout(Duration::from_secs(30), async {
            let client = Identity::from_seed(&URL_SAFE_NO_PAD.encode([1; 32])).unwrap();
            let server = Arc::new(Identity::from_seed(&URL_SAFE_NO_PAD.encode([2; 32])).unwrap());
            let (keys, allowed) = watch::channel(vec![client.public_key()]);
            let (sender, mut commands) = mpsc::channel(1);
            let journal = SQLite::new(":memory:").await.unwrap();
            journal
                .insert_packet(
                    None,
                    &"test".into(),
                    None,
                    &meshtastic::MeshPacket {
                        id: 41,
                        ..Default::default()
                    },
                    None,
                    None,
                    None,
                )
                .await
                .unwrap();

            let mut peer = softnode_rtc::open().await.unwrap();
            let channel = peer
                .connection
                .create_data_channel("softnode-v1", None)
                .await
                .unwrap();
            let offer = peer.connection.create_offer(None).await.unwrap();
            peer.connection.set_local_description(offer).await.unwrap();
            let offer = client
                .sign(peer.description().await.unwrap(), None)
                .unwrap();
            let verified = Description::verify(&offer, &keys.borrow(), None).unwrap();

            let (emit, answer_rx) = oneshot::channel();
            let task = tokio::spawn(answer(
                offer.clone(),
                verified,
                server.clone(),
                allowed,
                journal.clone(),
                sender.clone(),
                |reply| {
                    let _ = emit.send(reply);
                },
            ));
            let response = Description::verify(
                &answer_rx.await.unwrap(),
                &[server.public_key()],
                Some(&offer),
            )
            .unwrap();
            peer.connection
                .set_remote_description(serde_json::from_str(&response.sdp).unwrap())
                .await
                .unwrap();

            loop {
                match channel.poll().await.unwrap() {
                    DataChannelEvent::OnOpen => {
                        let request = Request {
                            operation: Some(request::Operation::Subscribe(Subscribe {
                                after_sequence: 0,
                            })),
                        };
                        channel
                            .send(request.encode_to_vec().as_slice().into())
                            .await
                            .unwrap();
                    }
                    DataChannelEvent::OnMessage(msg) => {
                        let reply = Reply::decode(msg.data.as_ref()).unwrap();
                        let Some(reply::Result::Packets(batch)) = reply.result else {
                            panic!("expected journal packet");
                        };
                        assert_eq!(batch.packets[0].sequence, 1);
                        break;
                    }
                    DataChannelEvent::OnClose => panic!("channel closed before the journal reply"),
                    _ => {}
                }
            }

            keys.send_replace(Vec::new());
            task.await.unwrap().unwrap();
            assert!(Description::verify(&offer, &keys.borrow(), None).is_err());
            peer.connection.close().await.unwrap();

            let socket =
                std::env::temp_dir().join(format!("softnode-{:016x}.sock", rand::random::<u64>()));
            let uid = UnixStream::pair().unwrap().0.peer_cred().unwrap().uid();
            let config = IpcConfig {
                socket: socket.clone(),
                users: [(
                    uid,
                    IpcAccess {
                        read: true,
                        send: vec!["radio".into()],
                    },
                )]
                .into(),
            };
            let ipc = tokio::spawn(ipc::run(config, journal, sender));
            let stream = loop {
                match UnixStream::connect(&socket).await {
                    Ok(stream) => break stream,
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                    Err(error) => panic!("connect to IPC: {error}"),
                }
            };
            std::fs::remove_file(socket).unwrap();
            let mut framed = LengthDelimitedCodec::new().framed(stream);
            let request = Request {
                operation: Some(request::Operation::Subscribe(Subscribe {
                    after_sequence: 0,
                })),
            };
            framed
                .send(Bytes::from(request.encode_to_vec()))
                .await
                .unwrap();
            let bytes = framed.next().await.unwrap().unwrap();
            let reply = Reply::decode(bytes).unwrap();
            let Some(reply::Result::Packets(batch)) = reply.result else {
                panic!("expected local journal packet");
            };
            assert_eq!(batch.packets[0].sequence, 1);
            let send = Request {
                operation: Some(request::Operation::SendText(
                    meshtastic_connect::softnode::SendText {
                        connection: "radio".into(),
                        text: "hello".into(),
                        ..Default::default()
                    },
                )),
            };
            framed
                .send(Bytes::from(send.encode_to_vec()))
                .await
                .unwrap();
            let command = commands.recv().await.unwrap();
            assert_eq!(command.message.text, "hello");
            command.result.send(Ok(52)).unwrap();
            let reply = Reply::decode(framed.next().await.unwrap().unwrap()).unwrap();
            assert!(
                matches!(reply.result, Some(reply::Result::Sent(sent)) if sent.packet_id == 52)
            );
            ipc.abort();
        })
        .await
        .expect("WebRTC test timed out");
    }
}
