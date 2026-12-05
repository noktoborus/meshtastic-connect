//! Packet encryption and decryption.

use std::fmt;

use pki::PKI;
use symmetric::Symmetric;

pub mod pki;
pub mod symmetric;

/// Decrypt a Meshtastic payload.
pub trait Decrypt {
    /// Decrypt the payload with the nonce derived from its packet ID.
    fn decrypt(&self, packet_id: u32, data: Vec<u8>) -> crate::Result<Vec<u8>>;
}

/// A cipher for a channel or a pair of nodes.
pub enum Cryptor {
    /// A channel name and its shared-key cipher.
    Symmetric(String, Symmetric),
    /// A cipher for direct messages between peers.
    PKI(PKI),
}

impl fmt::Display for Cryptor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cryptor::Symmetric(name, _) => write!(f, "{}", name),
            Cryptor::PKI(_) => write!(f, "PKI"),
        }
    }
}

impl Decrypt for Cryptor {
    fn decrypt(&self, packet_id: u32, data: Vec<u8>) -> crate::Result<Vec<u8>> {
        match self {
            Cryptor::Symmetric(_, symmetric) => symmetric.decrypt(packet_id, data),
            Cryptor::PKI(pki) => pki.decrypt(packet_id, data),
        }
    }
}

/// Encrypt a Meshtastic payload.
pub trait Encrypt {
    /// Encrypt the payload with the nonce derived from its packet ID.
    fn encrypt(&self, packet_id: u32, data: Vec<u8>) -> crate::Result<Vec<u8>>;
}

impl Encrypt for Cryptor {
    fn encrypt(&self, packet_id: u32, buffer: Vec<u8>) -> crate::Result<Vec<u8>> {
        match self {
            Cryptor::Symmetric(_, symmetric) => symmetric.encrypt(packet_id, buffer),
            Cryptor::PKI(pki) => pki.encrypt(packet_id, buffer),
        }
    }
}
