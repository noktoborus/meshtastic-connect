use std::{io, net::SocketAddr, sync::Arc};

use futures::StreamExt;
use meshtastic_connect::softnode::MAX_MESSAGE_SIZE;
use tokio::{
    net::TcpListener,
    sync::{Semaphore, mpsc},
};
use tokio_util::codec::LengthDelimitedCodec;

use crate::{session, sqlite::SQLite};

pub(crate) async fn run(
    listen: SocketAddr,
    journal: SQLite,
    sender: mpsc::Sender<session::SendCommand>,
) -> io::Result<()> {
    let listener = TcpListener::bind(listen).await?;
    let slots = Arc::new(Semaphore::new(16));
    loop {
        let slot = slots
            .clone()
            .acquire_owned()
            .await
            .map_err(io::Error::other)?;
        let (stream, _) = listener.accept().await?;
        let (output, input) = LengthDelimitedCodec::builder()
            .max_frame_length(MAX_MESSAGE_SIZE)
            .new_framed(stream)
            .split();
        let journal = journal.clone();
        let sender = sender.clone();
        tokio::spawn(async move {
            let _slot = slot;
            if let Err(error) = session::serve(input, output, journal, sender, true, &[]).await {
                eprintln!("TCP session: {error}");
            }
        });
    }
}
