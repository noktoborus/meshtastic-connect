//! Errors returned by the library.

/// An error returned by the library.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The packet is too short to contain the authentication tag and nonce.
    #[error("PKI packet is too short: {actual} bytes")]
    ShortCiphertext {
        /// The packet length in bytes.
        actual: usize,
    },
    /// Packet authentication or decryption failed.
    #[error("PKI decryption failed")]
    Decrypt {
        /// The cipher error.
        #[source]
        source: ccm::Error,
    },
    /// Packet encryption failed.
    #[error("PKI encryption failed")]
    Encrypt {
        /// The cipher error.
        #[source]
        source: ccm::Error,
    },
    /// The cipher cannot produce a keystream of the requested length.
    #[error("cannot apply the AES keystream")]
    Keystream {
        /// The cipher error.
        #[source]
        source: ctr::cipher::StreamCipherError,
    },
    /// A key could not be decoded from base64.
    #[error("invalid base64 key")]
    KeyEncoding {
        /// The decoder error.
        #[source]
        source: base64::DecodeError,
    },
    /// A key has an unsupported byte length.
    #[error("expected a key with {expected}, got {actual} bytes")]
    KeyLength {
        /// The allowed lengths.
        expected: &'static str,
        /// The decoded length in bytes.
        actual: usize,
    },
    /// A Meshtastic node ID is not a valid number.
    #[error("invalid node ID")]
    NodeId {
        /// The integer parser error.
        #[source]
        source: std::num::ParseIntError,
    },
    /// A channel hash is not a valid number.
    #[error("invalid channel hash")]
    ChannelHash {
        /// The integer parser error.
        #[source]
        source: std::num::ParseIntError,
    },
}

/// A result returned by the library.
pub type Result<T> = std::result::Result<T, Error>;
