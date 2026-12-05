//! Packet summaries for the journal.

use super::byte_node_id::ByteNodeId;
use super::data::{DataVariant, DecryptError, DecryptTarget, StoredMeshPacket};
use chrono::{DateTime, Utc};
use meshtastic_connect::{
    keyring::{channel::ChannelHash, node_id::NodeId},
    meshtastic,
};
use prost::Message;

/// A packet formatted for the journal view.
pub struct JournalData {
    /// The time of the observation or packet.
    pub timestamp: DateTime<Utc>,
    /// The hop limit set by the sender.
    pub hop_start: u32,
    /// The remaining hop count.
    pub hop_limit: u32,
    /// The packet ID set by the sender.
    pub id: u32,
    /// The sending node.
    pub from: NodeId,
    /// The destination node or broadcast address.
    pub to: NodeId,
    /// The wire channel hash.
    pub channel: ChannelHash,
    /// Whether the packet arrived through MQTT.
    pub via_mqtt: bool,
    /// Whether the packet uses public-key encryption.
    pub is_pki: bool,
    /// Whether the payload is still encrypted.
    pub is_encrypted: bool,
    /// The gateway that forwarded the packet, if known.
    pub gateway: Option<NodeId>,
    /// The short address of the last relay.
    pub relay: ByteNodeId,
    /// The label for the kind of payload.
    pub message_type: String,
    /// A short description of the payload.
    pub message_hint: String,
}

impl From<StoredMeshPacket> for JournalData {
    fn from(stored_mesh_packet: StoredMeshPacket) -> Self {
        let message_type;
        let is_encrypted;
        let message_hint;

        if let Some(data) = stored_mesh_packet.data {
            match data {
                DataVariant::Encrypted(_) => {
                    message_type = "<encrypted>".into();
                    message_hint = "".into();
                    is_encrypted = true;
                }
                DataVariant::Decrypted(decrypt_target, data) => {
                    match decrypt_target {
                        DecryptTarget::Direct(_) => is_encrypted = false,
                        DecryptTarget::PKI => is_encrypted = true,
                        DecryptTarget::Channel(_) => is_encrypted = true,
                    }
                    message_type = data.portnum().as_str_name().into();
                    message_hint = match data.portnum() {
                        meshtastic::PortNum::TextMessageApp => {
                            String::from_utf8_lossy(data.payload.as_slice()).into()
                        }
                        meshtastic::PortNum::NeighborinfoApp => {
                            match meshtastic::NeighborInfo::decode(data.payload.as_slice()) {
                                Ok(decoded) => format!("neighbor_info: {:?}", decoded),
                                Err(e) => format!("<neighbor_info decoding error: {}>", e),
                            }
                        }
                        meshtastic::PortNum::StoreForwardApp => {
                            match meshtastic::StoreAndForward::decode(data.payload.as_slice()) {
                                Ok(decoded) => format!("store_and_forward: {:?}", decoded),
                                Err(e) => format!("<store_and_forward decoding error: {}>", e),
                            }
                        }
                        meshtastic::PortNum::PositionApp => {
                            match meshtastic::Position::decode(data.payload.as_slice()) {
                                Ok(position) => [
                                    format!("sensor_id: {}", position.sensor_id),
                                    format!("latitude_i: {:?}", position.latitude_i),
                                    format!("longitude_i: {:?}", position.longitude_i),
                                    format!("sats_in_view: {}", position.sats_in_view),
                                    format!("time: {}", position.time),
                                    format!("timestamp: {}", position.timestamp),
                                    format!("next_update: {}", position.next_update),
                                ]
                                .join("\n"),
                                Err(e) => format!("<position decoding error: {}>", e),
                            }
                        }
                        meshtastic::PortNum::NodeinfoApp => {
                            match meshtastic::User::decode(data.payload.as_slice()) {
                                Ok(node_info) => format!(
                                    "hw_model: {:#x}\nid: {}\nshort_name: {}\nlong_name: {}\nrole: {:?}",
                                    node_info.hw_model,
                                    node_info.id,
                                    node_info.short_name,
                                    node_info.long_name,
                                    node_info.role()
                                ),
                                Err(e) => format!("<node info decoding error: {}>", e),
                            }
                        }
                        meshtastic::PortNum::TelemetryApp => {
                            match meshtastic::Telemetry::decode(data.payload.as_slice()) {
                                Ok(telemetry) => {
                                    telemetry
                                        .variant
                                        .map_or("<empty>".to_string(), |v| match v {
                                            meshtastic::telemetry::Variant::DeviceMetrics(
                                                _device_metrics,
                                            ) => "DeviceMetrics".to_string(),
                                            meshtastic::telemetry::Variant::EnvironmentMetrics(
                                                _environment_metrics,
                                            ) => "EnvironmentMetrics".to_string(),
                                            meshtastic::telemetry::Variant::AirQualityMetrics(
                                                _air_quality_metrics,
                                            ) => "AirQualityMetrics".to_string(),
                                            meshtastic::telemetry::Variant::PowerMetrics(
                                                _power_metrics,
                                            ) => "PowerMetrics".to_string(),
                                            meshtastic::telemetry::Variant::LocalStats(
                                                _local_stats,
                                            ) => "LocalStats".to_string(),
                                            meshtastic::telemetry::Variant::HealthMetrics(
                                                health_metrics,
                                            ) => format!(
                                                "HealthMetrics: {}{}{}",
                                                health_metrics
                                                    .temperature
                                                    .map(|temp| format!("{} °C ", temp))
                                                    .unwrap_or("".to_string()),
                                                health_metrics
                                                    .heart_bpm
                                                    .map(|bpm| format!("{} BPM ", bpm))
                                                    .unwrap_or("".to_string()),
                                                health_metrics
                                                    .sp_o2
                                                    .map(|spo2| format!("SpO2 {}%", spo2))
                                                    .unwrap_or("".to_string()),
                                            ),
                                            meshtastic::telemetry::Variant::HostMetrics(
                                                _host_metrics,
                                            ) => "HostMetrics".to_string(),
                                        })
                                }
                                Err(e) => format!("<decoding error: {}>", e),
                            }
                        }
                        _ => "".into(),
                    };
                }
                DataVariant::DecryptError(decrypt_error, _) => {
                    is_encrypted = true;
                    match decrypt_error {
                        DecryptError::DecryptorNotFound => {
                            message_type = "<encrypted>".into();
                            message_hint = "".into();
                        }
                        DecryptError::DecryptFailed => {
                            message_type = "<decrypt error>".into();
                            message_hint = "error while decrypting".into();
                        }
                        DecryptError::ConstructFailed => {
                            message_type = "<decrypt error>".into();
                            message_hint = "protobuf error".into();
                        }
                    }
                }
            }
        } else {
            is_encrypted = false;
            message_type = "<empty>".into();
            message_hint = "".into();
        };

        JournalData {
            id: stored_mesh_packet.header.id,
            timestamp: stored_mesh_packet.store_timestamp,
            hop_start: stored_mesh_packet.header.hop_start,
            hop_limit: stored_mesh_packet.header.hop_limit,
            from: stored_mesh_packet.header.from,
            to: stored_mesh_packet.header.to,
            channel: stored_mesh_packet.header.channel.into(),
            via_mqtt: stored_mesh_packet.header.via_mqtt,
            is_pki: stored_mesh_packet.header.pki_encrypted,
            is_encrypted,
            gateway: stored_mesh_packet.gateway,
            relay: stored_mesh_packet.header.relay_node,
            message_type,
            message_hint,
        }
    }
}
