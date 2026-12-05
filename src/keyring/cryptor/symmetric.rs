//! AES encryption for shared channels.

use crate::keyring::key::Key;
use crate::keyring::node_id::NodeId;
use aes::{Aes128, Aes256};
use ctr::Ctr128BE;
use ctr::cipher::StreamCipherError;
use ctr::cipher::{KeyIvInit, StreamCipher};

use super::{Decrypt, Encrypt};

/// A channel cipher with a sender-specific nonce.
pub struct Symmetric {
    /// The sender used to build the nonce.
    pub from: NodeId,

    /// The shared channel key.
    pub key: Key,
}

fn prepare_nonce(packet_id: u32, from: NodeId) -> [u8; 16] {
    let mut nonce = [0u8; 16];

    nonce[..4].copy_from_slice(&packet_id.to_le_bytes());
    nonce[8..12].copy_from_slice(&from.to_bytes());

    nonce
}

fn crypt(
    key: &Key,
    packet_id: u32,
    from: NodeId,
    mut buffer: Vec<u8>,
) -> Result<Vec<u8>, StreamCipherError> {
    let nonce = prepare_nonce(packet_id, from);

    match key {
        Key::K128(key) => Ctr128BE::<Aes128>::new(key.as_bytes().into(), &nonce.into())
            .try_apply_keystream(&mut buffer),
        Key::K256(key) => Ctr128BE::<Aes256>::new(key.as_bytes().into(), &nonce.into())
            .try_apply_keystream(&mut buffer),
        Key::KIndex(key) => Ctr128BE::<Aes128>::new(key.as_bytes().into(), &nonce.into())
            .try_apply_keystream(&mut buffer),
    }?;
    Ok(buffer)
}

impl Decrypt for Symmetric {
    fn decrypt(&self, packet_id: u32, buffer: Vec<u8>) -> crate::Result<Vec<u8>> {
        crypt(&self.key, packet_id, self.from, buffer)
            .map_err(|source| crate::Error::Keystream { source })
    }
}

impl Encrypt for Symmetric {
    fn encrypt(&self, packet_id: u32, buffer: Vec<u8>) -> crate::Result<Vec<u8>> {
        crypt(&self.key, packet_id, self.from, buffer)
            .map_err(|source| crate::Error::Keystream { source })
    }
}
