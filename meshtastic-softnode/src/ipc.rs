use std::{io, os::unix::fs::PermissionsExt};

use futures::StreamExt;
use meshtastic_connect::softnode::MAX_MESSAGE_SIZE;
use tokio::{net::UnixListener, sync::mpsc};
use tokio_util::codec::LengthDelimitedCodec;

use crate::{config::IpcConfig, session, sqlite::SQLite};

pub(crate) async fn run(
    config: IpcConfig,
    journal: SQLite,
    sender: mpsc::Sender<session::SendCommand>,
) -> io::Result<()> {
    let listener = UnixListener::bind(&config.socket)?;
    std::fs::set_permissions(&config.socket, std::fs::Permissions::from_mode(0o660))?;
    loop {
        let (stream, _) = listener.accept().await?;
        let Ok(peer) = stream.peer_cred() else {
            continue;
        };
        let Some(access) = config.users.get(&peer.uid()).cloned() else {
            continue;
        };
        let (output, input) = LengthDelimitedCodec::builder()
            .max_frame_length(MAX_MESSAGE_SIZE)
            .new_framed(stream)
            .split();
        let journal = journal.clone();
        let sender = sender.clone();
        tokio::spawn(async move {
            if let Err(error) =
                session::serve(input, output, journal, sender, access.read, &access.send).await
            {
                eprintln!("IPC session: {error}");
            }
        });
    }
}
