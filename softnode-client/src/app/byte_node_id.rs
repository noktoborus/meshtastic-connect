//! Short addresses carried by the routing headers.

use std::fmt;

use meshtastic_connect::keyring::node_id::NodeId;

#[derive(
    Debug, serde::Deserialize, serde::Serialize, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Copy,
)]
/// The low byte of a Meshtastic node ID.
pub struct ByteNodeId(u8);

impl ByteNodeId {
    /// Return the zero address used when no hop is set.
    pub fn zero() -> Self {
        ByteNodeId(0)
    }
}

impl From<u32> for ByteNodeId {
    fn from(value: u32) -> Self {
        ByteNodeId(value.to_ne_bytes()[0])
    }
}

impl From<NodeId> for ByteNodeId {
    fn from(node_id: NodeId) -> Self {
        ByteNodeId(node_id.to_bytes()[0])
    }
}

impl TryFrom<&str> for ByteNodeId {
    type Error = crate::Error;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        let hex = if value.len() == 3 {
            value.get(1..).unwrap_or(value)
        } else {
            value
        };
        u8::from_str_radix(hex, 16)
            .map(Self)
            .map_err(|source| crate::Error::ByteNodeId { source })
    }
}

impl fmt::Display for ByteNodeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "*{:02x}", self.0)
    }
}

impl PartialEq<NodeId> for ByteNodeId {
    fn eq(&self, other: &NodeId) -> bool {
        self.0 == other.to_bytes()[0]
    }
}
