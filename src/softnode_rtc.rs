//! Native WebRTC peer setup shared by the server and desktop client.

use std::{io, sync::Arc, time::Duration};

use tokio::sync::mpsc;
use webrtc::{
    data_channel::DataChannel,
    peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
    },
};

/// The peer and its signaling events.
pub struct Peer<P> {
    /// The WebRTC connection.
    pub connection: P,
    /// The data channel offered by the remote peer.
    pub remote: mpsc::Receiver<Arc<dyn DataChannel>>,
    gathered: mpsc::Receiver<()>,
}

struct Events {
    gathered: mpsc::Sender<()>,
    remote: mpsc::Sender<Arc<dyn DataChannel>>,
}

#[async_trait::async_trait]
impl PeerConnectionEventHandler for Events {
    async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
        if state == RTCIceGatheringState::Complete {
            let _ = self.gathered.try_send(());
        }
    }

    async fn on_data_channel(&self, channel: Arc<dyn DataChannel>) {
        if let Err(error) = self.remote.try_send(channel) {
            let _ = error.into_inner().close().await;
        }
    }
}

/// Open a peer using locally gathered ICE candidates.
pub async fn open() -> io::Result<Peer<impl PeerConnection>> {
    let (gathered_tx, gathered) = mpsc::channel(1);
    let (remote_tx, remote) = mpsc::channel(1);
    let connection = PeerConnectionBuilder::new()
        .with_handler(Arc::new(Events {
            gathered: gathered_tx,
            remote: remote_tx,
        }))
        .with_udp_addrs(vec!["0.0.0.0:0"])
        .with_data_channel_send_buffer_limit(256 * 1024)
        .build()
        .await
        .map_err(io::Error::other)?;
    Ok(Peer {
        connection,
        remote,
        gathered,
    })
}

impl<P: PeerConnection> Peer<P> {
    /// Read the local description after ICE gathering ends.
    pub async fn description(&mut self) -> io::Result<String> {
        tokio::time::timeout(Duration::from_secs(10), self.gathered.recv())
            .await
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("ICE gathering closed"))?;
        let desc = self
            .connection
            .local_description()
            .await
            .ok_or_else(|| io::Error::other("missing local description"))?;
        serde_json::to_string(&desc).map_err(io::Error::other)
    }
}
