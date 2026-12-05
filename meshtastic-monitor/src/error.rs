#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("invalid protobuf payload on {port:?}")]
    Payload {
        port: meshtastic_connect::meshtastic::PortNum,
        #[source]
        source: prost::DecodeError,
    },
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
