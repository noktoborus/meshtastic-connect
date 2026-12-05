//! TCP transport for a radio.

use std::net::SocketAddr;

use tokio::net::TcpStream;
use tokio_util::codec::Decoder;

use super::{Stream, codec::MeshtasticStreamCodec};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
/// Settings for a TCP connection.
pub struct TcpBuilder {
    /// The radio’s TCP address.
    pub socket_addr: SocketAddr,
}

impl TcpBuilder {
    /// Set the address of the radio.
    pub fn new(socket_addr: SocketAddr) -> Self {
        Self { socket_addr }
    }

    /// Open the TCP connection.
    pub async fn connect(&self) -> Result<Stream, std::io::Error> {
        let tcp = TcpStream::connect(self.socket_addr).await?;
        let framed = MeshtasticStreamCodec {}.framed(tcp);
        Ok(Stream::Tcp(framed))
    }
}
