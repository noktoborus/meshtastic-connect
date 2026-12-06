use chrono::DateTime;
use futures::channel::mpsc;
use meshtastic_connect::{
    meshtastic,
    softnode::{self, Reply, Request, reply, request},
};
use prost::Message;

use super::data::{
    DataVariant, DecryptTarget, StoreMeshRxInfo, StoredMeshHeader, StoredMeshPacket,
};

pub(super) struct Link {
    #[cfg_attr(
        not(unix),
        expect(dead_code, reason = "Dropping the sender closes the read-only link.")
    )]
    pub requests: mpsc::Sender<Request>,
    pub events: mpsc::Receiver<Event>,
    #[cfg(unix)]
    pub can_send: bool,
}

pub(super) enum Event {
    Reply(Reply),
    Status(String),
}

pub(super) fn subscription(after_sequence: u64) -> Request {
    Request {
        operation: Some(request::Operation::Subscribe(softnode::Subscribe {
            after_sequence,
            history_seconds: Some(2 * 60 * 60),
        })),
    }
}

pub(super) fn emit(
    events: &mut mpsc::Sender<Event>,
    event: Event,
    ctx: &egui::Context,
) -> Result<(), mpsc::TrySendError<Event>> {
    events.try_send(event)?;
    ctx.request_repaint();
    Ok(())
}

pub(super) fn decode_packet(record: softnode::Packet) -> Option<StoredMeshPacket> {
    let packet = meshtastic::MeshPacket::decode(record.mesh_packet.as_slice()).ok()?;
    let priority = meshtastic::mesh_packet::Priority::try_from(packet.priority).map_or_else(
        |_| packet.priority.to_string(),
        |value| value.as_str_name().to_owned(),
    );
    let data = packet.payload_variant.map(|payload| match payload {
        meshtastic::mesh_packet::PayloadVariant::Decoded(data) => {
            DataVariant::Decrypted(DecryptTarget::Direct(packet.channel), data)
        }
        meshtastic::mesh_packet::PayloadVariant::Encrypted(data) => DataVariant::Encrypted(data),
    });
    let rx = if packet.rx_time != 0 || packet.rx_rssi != 0 || packet.rx_snr != 0.0 {
        Some(StoreMeshRxInfo {
            rx_time: DateTime::from_timestamp(i64::from(packet.rx_time), 0)?,
            rx_snr: packet.rx_snr,
            rx_rssi: packet.rx_rssi,
        })
    } else {
        None
    };
    Some(StoredMeshPacket {
        sequence_number: record.sequence,
        store_timestamp: DateTime::from_timestamp_millis(record.stored_at_ms)?,
        gateway: record.gateway.map(Into::into),
        connection_name: record.connection,
        connection_hint: record.connection_hint,
        header: StoredMeshHeader {
            from: packet.from.into(),
            to: packet.to.into(),
            channel: packet.channel,
            id: packet.id,
            priority,
            via_mqtt: packet.via_mqtt,
            rx,
            hop_limit: packet.hop_limit,
            hop_start: packet.hop_start,
            pki_encrypted: packet.pki_encrypted,
            next_hop: packet.next_hop.into(),
            relay_node: packet.relay_node.into(),
        },
        data,
    })
}

pub(super) fn unpack(event: Event, packets: &mut Vec<StoredMeshPacket>, status: &mut String) {
    match event {
        Event::Reply(Reply {
            result: Some(reply::Result::Packets(batch)),
        }) => {
            for packet in batch.packets {
                if let Some(packet) = decode_packet(packet) {
                    packets.push(packet);
                }
            }
        }
        Event::Reply(Reply {
            result: Some(reply::Result::Sent(sent)),
        }) => {
            *status = format!("Sent packet {}", sent.packet_id);
        }
        Event::Reply(Reply {
            result: Some(reply::Result::Rejected(rejection)),
        }) => {
            *status = rejection.message;
        }
        Event::Reply(_) => {}
        Event::Status(message) => *status = message,
    }
}

pub(super) fn connect_tcp(address: String, after: u64, ctx: egui::Context) -> Link {
    connect(
        async move { tokio::net::TcpStream::connect(address).await },
        after,
        ctx,
        false,
    )
}

#[cfg(unix)]
pub(super) fn connect_ipc(path: String, after: u64, ctx: egui::Context) -> Link {
    connect(
        async move { tokio::net::UnixStream::connect(path).await },
        after,
        ctx,
        true,
    )
}

fn connect<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + 'static>(
    open: impl Future<Output = std::io::Result<T>> + Send + 'static,
    after: u64,
    ctx: egui::Context,
    #[cfg_attr(not(unix), allow(unused_variables))] can_send: bool,
) -> Link {
    use futures::{SinkExt, StreamExt};
    use tokio_util::codec::LengthDelimitedCodec;

    let (requests, mut commands) = mpsc::channel::<Request>(8);
    let (mut output, events) = mpsc::channel(256);
    std::thread::spawn(move || {
        let run =
            || -> std::io::Result<()> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(async {
                let stream = open.await?;
                let (mut writer, mut reader) = LengthDelimitedCodec::builder()
                    .max_frame_length(softnode::MAX_MESSAGE_SIZE)
                    .new_framed(stream)
                    .split::<bytes::Bytes>();
                writer.send(subscription(after).encode_to_vec().into()).await?;
                emit(&mut output, Event::Status("Connected".into()), &ctx)
                    .map_err(std::io::Error::other)?;
                loop {
                    tokio::select! {
                        command = commands.next() => {
                            let Some(command) = command else { return Ok(()) };
                            writer.send(command.encode_to_vec().into()).await?;
                        }
                        frame = reader.next() => {
                            let Some(frame) = frame else { return Ok(()) };
                            let reply = Reply::decode(frame?.as_ref())?;
                            output.send(Event::Reply(reply)).await.map_err(std::io::Error::other)?;
                            ctx.request_repaint();
                        }
                    }
                }
            })
            };
        let status = match run() {
            Ok(()) => "Disconnected".into(),
            Err(error) => error.to_string(),
        };
        let _ = emit(&mut output, Event::Status(status), &ctx);
    });
    Link {
        requests,
        events,
        #[cfg(unix)]
        can_send,
    }
}
