use std::{io, time::Duration};

use bytes::Bytes;
use futures::{Sink, SinkExt, Stream, StreamExt};
use meshtastic_connect::softnode::{self, Reply, Request, reply, request};
use prost::Message;
use tokio::sync::{mpsc, oneshot};

use crate::sqlite::SQLite;

pub(crate) struct SendCommand {
    pub message: softnode::SendText,
    pub result: oneshot::Sender<io::Result<u32>>,
}

pub(crate) async fn serve<B: AsRef<[u8]>>(
    mut input: impl Stream<Item = io::Result<B>> + Unpin,
    mut output: impl Sink<Bytes, Error = io::Error> + Unpin,
    journal: SQLite,
    sender: mpsc::Sender<SendCommand>,
    read: bool,
    connections: &[String],
) -> io::Result<()> {
    let mut changes = journal.changes.subscribe();
    let mut cursor = None;
    let mut scan = false;
    loop {
        if scan {
            changes.borrow_and_update();
        }
        let packet = match (scan, cursor) {
            (true, Some(after)) => journal
                .select_packet(after)
                .await
                .map_err(io::Error::other)?,
            _ => None,
        };
        scan = packet.is_some();
        let reply = tokio::select! {
            biased;
            message = input.next() => {
                let Some(message) = message else { return Ok(()) };
                let bytes = message?;
                if bytes.as_ref().len() > softnode::MAX_MESSAGE_SIZE {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "oversize request"));
                }
                let request = Request::decode(bytes.as_ref()).map_err(io::Error::other)?;
                match request.operation {
                    Some(request::Operation::Subscribe(sub)) if read && cursor.is_none() => {
                        let earliest = match sub.history_seconds {
                            Some(seconds) => journal.recent_cursor(seconds).await.map_err(io::Error::other)?,
                            None => 0,
                        };
                        cursor = Some(sub.after_sequence.max(earliest));
                        scan = true;
                        continue;
                    }
                    Some(request::Operation::SendText(message)) if connections.contains(&message.connection) => {
                        let (result, response) = oneshot::channel();
                        sender.send(SendCommand { message, result }).await.map_err(io::Error::other)?;
                        match response.await.map_err(io::Error::other)? {
                            Ok(packet_id) => reply::Result::Sent(softnode::Sent { packet_id }),
                            Err(error) => reply::Result::Rejected(softnode::Rejected { message: error.to_string() }),
                        }
                    }
                    _ => reply::Result::Rejected(softnode::Rejected { message: "request denied".into() }),
                }
            }
            ready = changes.changed(), if cursor.is_some() && packet.is_none() => {
                if ready.is_err() { return Ok(()) }
                scan = true;
                continue;
            }
            Some(packet) = async { packet } => {
                cursor = Some(packet.sequence);
                reply::Result::Packets(softnode::PacketBatch { packets: vec![packet] })
            }
        };
        let reply = Reply {
            result: Some(reply),
        };
        if reply.encoded_len() > softnode::MAX_MESSAGE_SIZE {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "oversize reply"));
        }
        tokio::time::timeout(
            Duration::from_secs(15),
            output.send(reply.encode_to_vec().into()),
        )
        .await
        .map_err(io::Error::other)??;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::mpsc as wire;

    #[tokio::test]
    async fn read_only_sessions_cannot_send() {
        let (mut client, input) = wire::channel(4);
        let (output, mut replies) = wire::channel(4);
        let journal = SQLite::new(":memory:").await.unwrap();
        let (commands, mut router) = mpsc::channel(1);
        let server = tokio::spawn(serve(
            input.map(Ok::<Bytes, io::Error>),
            output.sink_map_err(io::Error::other),
            journal,
            commands,
            true,
            &[],
        ));
        let request = Request {
            operation: Some(request::Operation::SendText(softnode::SendText {
                connection: "radio".into(),
                text: "hello".into(),
                ..Default::default()
            })),
        };
        client.send(request.encode_to_vec().into()).await.unwrap();
        let reply = Reply::decode(replies.next().await.unwrap()).unwrap();
        assert!(matches!(reply.result, Some(reply::Result::Rejected(_))));
        assert!(matches!(
            router.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        drop(client);
        server.await.unwrap().unwrap();
    }
}
