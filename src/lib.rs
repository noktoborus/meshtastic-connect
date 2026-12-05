//! Meshtastic packets, key management, and transport.

pub mod error;
pub use error::{Error, Result};

pub mod keyring;
/// Message types generated from the Meshtastic protobuf schemas.
#[allow(missing_docs, clippy::all)]
pub mod meshtastic;
#[cfg(feature = "display")]
pub mod meshtastic_display;
#[cfg(feature = "transport")]
pub mod transport;

/// Messages shared by the Softnode server and clients.
pub mod softnode {
    #[allow(missing_docs)]
    mod wire {
        include!(concat!(env!("OUT_DIR"), "/softnode.v1.rs"));
    }
    pub use wire::*;

    /// Largest encoded message accepted by either provider.
    pub const MAX_MESSAGE_SIZE: usize = 64 * 1024;
}
/// Signed descriptions for the Softnode WebRTC provider.
pub mod softnode_signaling;

#[cfg(all(feature = "rtc", not(target_arch = "wasm32")))]
pub mod softnode_rtc;
