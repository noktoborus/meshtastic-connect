//! Channel and peer key formats.

use crate::Error;
use base64::{Engine, engine::general_purpose};
use rand::RngExt;
use serde::de::{self, Deserialize, Deserializer};
use serde::ser::{Serialize, Serializer};
use std::fmt;
use x25519_dalek::{PublicKey, StaticSecret};

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Eq, Hash)]
/// A preset channel key derived from a one-byte index.
pub struct KIndex(
    /// The expanded key bytes.
    pub [u8; 16],
);

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Eq, Hash)]
/// A 128-bit AES key.
pub struct K128(
    /// The raw key bytes.
    pub [u8; 16],
);

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Eq, Hash)]
/// A 256-bit AES key or an X25519 key.
pub struct K256(
    /// The raw key bytes.
    pub [u8; 32],
);

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Eq, Hash)]
/// A supported Meshtastic channel key.
pub enum Key {
    /// A preset channel key.
    KIndex(KIndex),
    /// A 128-bit AES key.
    K128(K128),
    /// A 256-bit AES key.
    K256(K256),
}

impl Default for K128 {
    fn default() -> Self {
        let mut rng = rand::rng();

        K128(rng.random())
    }
}

impl Default for K256 {
    fn default() -> Self {
        let mut rng = rand::rng();

        K256(rng.random())
    }
}

const DEFAULT_PSK: [u8; 16] = [
    0xd4, 0xf1, 0xbb, 0x3a, 0x20, 0x29, 0x07, 0x59, 0xf0, 0xbc, 0xff, 0xab, 0xcf, 0x4e, 0x69, 0x01,
];

impl Default for KIndex {
    fn default() -> Self {
        Self(DEFAULT_PSK)
    }
}

impl KIndex {
    /// Borrow the bytes used by the cipher.
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl K256 {
    /// Borrow the bytes used by the cipher.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Derive the X25519 public key from this private key.
    pub fn public_key(&self) -> K256 {
        let secret = StaticSecret::from(*self.as_bytes());

        K256(PublicKey::from(&secret).to_bytes())
    }
}

impl K128 {
    /// Borrow the bytes used by the cipher.
    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl Key {
    /// Borrow the bytes used by the cipher.
    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Key::KIndex(kindex) => kindex.as_bytes(),
            Key::K128(k128) => k128.as_bytes(),
            Key::K256(k256) => k256.as_bytes(),
        }
    }
}

impl From<[u8; 16]> for K128 {
    fn from(value: [u8; 16]) -> Self {
        K128(value)
    }
}

impl From<[u8; 32]> for K256 {
    fn from(value: [u8; 32]) -> Self {
        K256(value)
    }
}

/// Expand the preset index by replacing the last byte of the default key.
impl From<[u8; 1]> for KIndex {
    fn from(value: [u8; 1]) -> Self {
        let index = value[0];
        let mut key = DEFAULT_PSK;
        key[15] = index;
        KIndex(key)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::KIndex(kindex) => write!(f, "{}", kindex),
            Key::K128(key) => write!(f, "{}", key),
            Key::K256(key) => write!(f, "{}", key),
        }
    }
}

impl fmt::Display for K256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", general_purpose::STANDARD.encode(self.0))
    }
}

impl fmt::Display for K128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", general_purpose::STANDARD.encode(self.0))
    }
}

impl fmt::Display for KIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", general_purpose::STANDARD.encode([self.0[15]]))
    }
}

impl TryFrom<&str> for K256 {
    type Error = Error;

    fn try_from(base64_key: &str) -> Result<Self, Self::Error> {
        let bytes = general_purpose::STANDARD
            .decode(base64_key)
            .map_err(|source| Error::KeyEncoding { source })?;

        let actual = bytes.len();
        let bytes = bytes.try_into().map_err(|_| Error::KeyLength {
            expected: "32 bytes",
            actual,
        })?;
        Ok(K256(bytes))
    }
}

impl TryFrom<&str> for KIndex {
    type Error = Error;

    fn try_from(base64_key: &str) -> Result<Self, Self::Error> {
        let bytes = general_purpose::STANDARD
            .decode(base64_key)
            .map_err(|source| Error::KeyEncoding { source })?;

        bytes.try_into()
    }
}

impl TryFrom<Vec<u8>> for KIndex {
    type Error = Error;

    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        match bytes.as_slice() {
            [index] => Ok(KIndex::from([*index])),
            _ => Err(Error::KeyLength {
                expected: "1 byte",
                actual: bytes.len(),
            }),
        }
    }
}

impl TryFrom<String> for K256 {
    type Error = Error;

    fn try_from(base64_key: String) -> Result<Self, Self::Error> {
        base64_key.as_str().try_into()
    }
}

impl TryFrom<String> for KIndex {
    type Error = Error;

    fn try_from(base64_key: String) -> Result<Self, Self::Error> {
        base64_key.as_str().try_into()
    }
}

impl TryFrom<String> for Key {
    type Error = Error;

    fn try_from(base64_key: String) -> Result<Self, Self::Error> {
        Key::try_from(base64_key.as_str())
    }
}

impl TryFrom<&str> for Key {
    type Error = Error;

    fn try_from(base64_key: &str) -> Result<Self, Self::Error> {
        let bytes = general_purpose::STANDARD
            .decode(base64_key)
            .map_err(|source| Error::KeyEncoding { source })?;

        Key::try_from(bytes)
    }
}

impl TryFrom<Vec<u8>> for Key {
    type Error = Error;

    fn try_from(bytes: Vec<u8>) -> Result<Self, Self::Error> {
        let len = bytes.len();

        match len {
            1 => Ok(Key::KIndex(bytes.try_into()?)),
            0 | 2..=16 => Ok(Key::K128(K128(vec_to_array16_padded(bytes)))),
            17..=32 => Ok(Key::K256(K256(vec_to_array32_padded(bytes)))),
            _ => Err(Error::KeyLength {
                expected: "at most 32 bytes",
                actual: len,
            }),
        }
    }
}

impl Serialize for Key {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        s.try_into().map_err(de::Error::custom)
    }
}

impl Serialize for K256 {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for K256 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        s.try_into().map_err(de::Error::custom)
    }
}

fn vec_to_array32_padded(vec: Vec<u8>) -> [u8; 32] {
    let mut array = [0u8; 32];
    let len = vec.len().min(32);
    array[..len].copy_from_slice(&vec[..len]);
    array
}

fn vec_to_array16_padded(vec: Vec<u8>) -> [u8; 16] {
    let mut array = [0u8; 16];
    let len = vec.len().min(16);
    array[..len].copy_from_slice(&vec[..len]);
    array
}
