//! Encryption of direct messages between peers.

use super::{Decrypt, Encrypt};
use crate::keyring::{key::K256, node_id::NodeId};
use aes::Aes256;
use ccm::{
    Ccm, KeyInit,
    aead::{self, Aead},
};
use rand::RngExt;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

#[derive(Debug)]
/// A cipher using a secret derived from the two peers’ keys.
pub struct PKI {
    from: NodeId,

    shared_key: K256,
}

impl PKI {
    /// Derive a cipher from the remote public key and local private key.
    pub fn new(remote: NodeId, remote_pubkey: K256, local_privkey: K256) -> Self {
        let remote_public = PublicKey::from(*remote_pubkey.as_bytes());
        let local_secret = StaticSecret::from(*local_privkey.as_bytes());
        let shared_secret = local_secret.diffie_hellman(&remote_public);
        let digest: [u8; 32] = Sha256::digest(shared_secret.as_bytes()).into();

        Self {
            from: remote,
            shared_key: digest.into(),
        }
    }
}

fn prepare_nonce(packet_id: u32, from: NodeId, extra_nonce: &[u8; 4]) -> [u8; 13] {
    let mut nonce = [0u8; 13];

    nonce[..4].copy_from_slice(&packet_id.to_le_bytes());
    nonce[4..8].copy_from_slice(extra_nonce);
    nonce[8..12].copy_from_slice(&from.to_bytes());

    nonce
}

const AUTH_LEN: usize = 8;
const EXTRA_NONCE_LEN: usize = 4;

impl Decrypt for PKI {
    fn decrypt(&self, packet_id: u32, buffer: Vec<u8>) -> crate::Result<Vec<u8>> {
        if buffer.len() < AUTH_LEN + EXTRA_NONCE_LEN {
            return Err(crate::Error::ShortCiphertext {
                actual: buffer.len(),
            });
        }

        let (ciphertext_with_auth, tail) = buffer.split_at(buffer.len() - EXTRA_NONCE_LEN);
        let nonce = prepare_nonce(packet_id, self.from, tail.try_into().unwrap());

        let cipher = Ccm::<Aes256, ccm::consts::U8, ccm::consts::U13>::new(
            self.shared_key.as_bytes().into(),
        );

        cipher
            .decrypt(
                (&nonce).into(),
                aead::Payload {
                    msg: ciphertext_with_auth,
                    aad: &[],
                },
            )
            .map_err(|source| crate::Error::Decrypt { source })
    }
}

fn generate_extra_nonce() -> [u8; EXTRA_NONCE_LEN] {
    rand::rng().random()
}

impl Encrypt for PKI {
    fn encrypt(&self, packet_id: u32, buffer: Vec<u8>) -> crate::Result<Vec<u8>> {
        let extra_nonce = generate_extra_nonce();
        let nonce = prepare_nonce(packet_id, self.from, &extra_nonce);

        let cipher = Ccm::<Aes256, ccm::consts::U8, ccm::consts::U13>::new(
            self.shared_key.as_bytes().into(),
        );

        let mut ciphertext_with_auth = cipher
            .encrypt(
                (&nonce).into(),
                aead::Payload {
                    msg: &buffer,
                    aad: &[],
                },
            )
            .map_err(|source| crate::Error::Encrypt { source })?;

        ciphertext_with_auth.extend_from_slice(&extra_nonce);
        Ok(ciphertext_with_auth)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_a_packet_from_the_remote_peer() {
        let sender = K256::from([3; 32]);
        let receiver = K256::from([5; 32]);
        let node: NodeId = 123.into();
        let encryptor = PKI::new(node, receiver.public_key(), sender);
        let decryptor = PKI::new(node, sender.public_key(), receiver);
        let payload = vec![1, 2, 3];
        let packet = encryptor.encrypt(456, payload.clone()).unwrap();
        assert_eq!(decryptor.decrypt(456, packet).unwrap(), payload);
    }
}
