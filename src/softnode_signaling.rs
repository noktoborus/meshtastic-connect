//! Signed manual WebRTC signaling for Softnode.

use std::io;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as BASE64};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

const MAX_SDP: usize = 32 * 1024;

/// A device signing identity.
pub struct Identity(SigningKey);

impl Identity {
    /// Load a base64url-encoded Ed25519 seed.
    pub fn from_seed(seed: &str) -> io::Result<Self> {
        let bytes = BASE64.decode(seed.trim()).map_err(io::Error::other)?;
        let bytes: [u8; 32] = bytes
            .try_into()
            .map_err(|_| io::Error::other("expected a 32-byte seed"))?;
        Ok(Self(SigningKey::from_bytes(&bytes)))
    }

    /// Return the public key for the peer's allowlist.
    pub fn public_key(&self) -> String {
        BASE64.encode(self.0.verifying_key().to_bytes())
    }

    /// Sign a description. An answer must name the exact signed offer.
    pub fn sign(&self, sdp: String, offer: Option<&str>) -> io::Result<String> {
        let mut description = Description {
            key: self.public_key(),
            sdp,
            signature: String::new(),
        };
        description.signature = BASE64.encode(self.0.sign(&description.payload(offer)?).to_bytes());
        serde_json::to_string(&description).map_err(io::Error::other)
    }
}

/// A verified peer's signaling identity and description.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Description {
    /// The peer's public key in base64url form.
    pub key: String,
    /// The exact JSON session description signed by the peer.
    pub sdp: String,
    signature: String,
}

impl Description {
    /// Verify a signed description before passing it to the WebRTC stack.
    pub fn verify(encoded: &str, allowed: &[String], offer: Option<&str>) -> io::Result<Self> {
        if encoded.len() > MAX_SDP * 2 {
            return Err(io::Error::other("oversize signaling message"));
        }
        let description: Self = serde_json::from_str(encoded).map_err(io::Error::other)?;
        if !allowed.contains(&description.key) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "peer key is not registered",
            ));
        }
        let bytes: [u8; 32] = BASE64
            .decode(&description.key)
            .map_err(io::Error::other)?
            .try_into()
            .map_err(|_| io::Error::other("invalid public key length"))?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(io::Error::other)?;
        let signature = Signature::from_slice(
            &BASE64
                .decode(&description.signature)
                .map_err(io::Error::other)?,
        )
        .map_err(io::Error::other)?;
        key.verify_strict(&description.payload(offer)?, &signature)
            .map_err(io::Error::other)?;
        Ok(description)
    }

    fn payload(&self, offer: Option<&str>) -> io::Result<Vec<u8>> {
        use sha2::{Digest, Sha256};

        if self.sdp.len() > MAX_SDP {
            return Err(io::Error::other("oversize session description"));
        }
        let mut payload = b"softnode-webrtc-v1\0".to_vec();
        if let Some(offer) = offer {
            payload.push(1);
            payload.extend_from_slice(&Sha256::digest(offer.as_bytes()));
        } else {
            payload.push(0);
        }
        payload.extend_from_slice(self.sdp.as_bytes());
        Ok(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_is_bound_to_the_offer_and_registered_key() {
        let identity = Identity::from_seed(&BASE64.encode([7; 32])).unwrap();
        let allowed = [identity.public_key()];
        let signed = identity.sign("answer".into(), Some("offer 1")).unwrap();

        assert!(Description::verify(&signed, &allowed, Some("offer 1")).is_ok());
        assert!(Description::verify(&signed, &allowed, Some("offer 2")).is_err());
        assert!(Description::verify(&signed, &[], Some("offer 1")).is_err());
        assert!(
            Description::verify(
                &signed.replace("answer", "edited"),
                &allowed,
                Some("offer 1")
            )
            .is_err()
        );
    }
}
