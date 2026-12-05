//! Errors returned by the client.

/// An error when processing mesh data.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A short node ID is not a valid number.
    #[error("invalid short node ID")]
    ByteNodeId {
        /// The integer parser error.
        #[source]
        source: std::num::ParseIntError,
    },
    /// A payload does not match the protobuf type for its port.
    #[error("invalid protobuf payload on {port:?}")]
    Payload {
        /// The port named in the mesh packet.
        port: meshtastic_connect::meshtastic::PortNum,
        /// The protobuf decoder error.
        #[source]
        source: prost::DecodeError,
    },
    /// The public key announced by a node has an invalid length.
    #[error("invalid public key in node info")]
    PublicKey {
        /// The key parser error.
        #[source]
        source: meshtastic_connect::Error,
    },
    /// A telemetry message lacks a measurement.
    #[error("missing telemetry measurement")]
    EmptyTelemetry,
}

/// A result returned by the client.
pub type Result<T> = std::result::Result<T, Error>;
