//! Packet records and statistics used by the journal and client.

use chrono::{DateTime, Utc};
use meshtastic_connect::{
    keyring::{Keyring, cryptor::Decrypt, key::Key, node_id::NodeId},
    meshtastic,
};
use prost::Message;
use std::collections::HashMap;

use crate::app::node_book::NodeBook;

use super::byte_node_id::ByteNodeId;

pub use super::journal_data::JournalData;
use super::telemetry_data::push_statistic;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
/// The key source for a decrypted payload.
pub enum DecryptTarget {
    /// Plain data with its original channel number.
    Direct(u32),
    /// A key derived from the two peers.
    PKI,
    /// The shared key for a named channel.
    Channel(String),
}

#[derive(Clone)]
/// The payload stored with a packet.
pub enum DataVariant {
    /// The original ciphertext.
    Encrypted(Vec<u8>),
    /// The key source and decoded payload.
    Decrypted(DecryptTarget, meshtastic::Data),
    /// The failure and original ciphertext.
    DecryptError(DecryptError, Vec<u8>),
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
/// The decryption outcome as stored in the journal.
pub enum DecryptError {
    /// The keyring has no matching key.
    DecryptorNotFound,
    /// The cipher could not decrypt the payload.
    DecryptFailed,
    /// The decrypted bytes were not a valid mesh payload.
    ConstructFailed,
}

#[derive(serde::Deserialize, serde::Serialize, Clone, PartialEq, PartialOrd)]
/// Receive metrics supplied by the radio.
pub struct StoreMeshRxInfo {
    /// The time at which the radio received the packet.
    pub rx_time: DateTime<Utc>,
    /// The received signal-to-noise ratio.
    pub rx_snr: f32,
    /// The received signal strength.
    pub rx_rssi: i32,
}

#[derive(Clone)]
/// The mesh packet header stored by the journal.
pub struct StoredMeshHeader {
    /// The sending node.
    pub from: NodeId,
    /// The destination node or broadcast address.
    pub to: NodeId,
    /// The wire channel hash.
    pub channel: u32,
    /// The packet ID set by the sender.
    pub id: u32,
    /// The packet priority as a protocol label.
    pub priority: String,
    /// Whether the packet arrived through MQTT.
    pub via_mqtt: bool,
    /// The radio receive metrics, if available.
    pub rx: Option<StoreMeshRxInfo>,
    /// The remaining hop count.
    pub hop_limit: u32,
    /// The hop limit set by the sender.
    pub hop_start: u32,
    /// Whether the packet uses public-key encryption.
    pub pki_encrypted: bool,
    /// The short address of the next hop.
    pub next_hop: ByteNodeId,
    /// The short address of the last relay.
    pub relay_node: ByteNodeId,
}

#[derive(Clone)]
/// One packet record returned by the journal API.
pub struct StoredMeshPacket {
    /// The journal sequence used for incremental sync.
    pub sequence_number: u64,
    /// The time the server recorded the packet.
    pub store_timestamp: DateTime<chrono::Utc>,
    /// The gateway that forwarded the packet, if known.
    pub gateway: Option<NodeId>,
    /// The name of the server connection.
    pub connection_name: String,
    /// Optional routing information from the connection.
    pub connection_hint: Option<String>,
    /// The mesh packet header.
    pub header: StoredMeshHeader,
    /// The payload and its decryption state, if present.
    pub data: Option<DataVariant>,
}

impl StoredMeshPacket {
    /// Try to decrypt the stored payload with the current keyring.
    pub fn decrypt(mut self, keyring: &Keyring) -> Self {
        if let Some(data) = self.data {
            let data = match data {
                DataVariant::Encrypted(items) | DataVariant::DecryptError(_, items) => {
                    if let Some(cryptor) = keyring.cryptor_for(
                        self.header.from,
                        self.header.to,
                        self.header.channel.into(),
                    ) {
                        if let Ok(decrypted) = cryptor.decrypt(self.header.id, items.clone()) {
                            if let Ok(data) = meshtastic::Data::decode(decrypted.as_slice()) {
                                match cryptor {
                                    meshtastic_connect::keyring::cryptor::Cryptor::Symmetric(
                                        name,
                                        _,
                                    ) => DataVariant::Decrypted(DecryptTarget::Channel(name), data),
                                    meshtastic_connect::keyring::cryptor::Cryptor::PKI(_) => {
                                        DataVariant::Decrypted(DecryptTarget::PKI, data)
                                    }
                                }
                            } else {
                                DataVariant::DecryptError(DecryptError::ConstructFailed, items)
                            }
                        } else {
                            DataVariant::DecryptError(DecryptError::DecryptFailed, items)
                        }
                    } else {
                        DataVariant::DecryptError(DecryptError::DecryptorNotFound, items)
                    }
                }
                DataVariant::Decrypted(target, items) => DataVariant::Decrypted(target, items),
            };

            self.data = Some(data);
        }
        self
    }
}

pub use super::telemetry_data::{NodeTelemetry, PowerMetrics, TelemetryValue, TelemetryVariant};

#[derive(serde::Deserialize, serde::Serialize, PartialEq)]
/// A position reported by a node.
pub struct Position {
    /// The sequence number in the position report.
    pub seq_number: u32,
    /// The time of the observation or packet.
    pub timestamp: DateTime<Utc>,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
    /// Altitude in meters.
    pub altitude: i32,
    /// Ground speed reported by the radio.
    pub speed: u32,
    /// Number of coordinate bits kept in the report.
    pub precision_bits: u32,
    /// The bounds of the area covered by the reported coordinates.
    pub precision_bounds: Vec<geo::Point>,
}

#[derive(serde::Deserialize, serde::Serialize, PartialEq, PartialOrd)]
/// The classification of a packet in the node history.
pub enum NodePacketType {
    /// A decoded payload labeled with its port name.
    Normal(String),
    /// An encrypted payload that has not been decoded.
    CannotDecrypt,
    /// A payload that could not be processed.
    Error,
    /// A packet without a payload.
    Empty,
}

#[derive(serde::Deserialize, serde::Serialize, PartialEq, PartialOrd)]
/// Packet details kept in the node history.
pub struct NodePacket {
    /// The time of the observation or packet.
    pub timestamp: DateTime<Utc>,
    /// The payload type or processing failure.
    pub packet_type: NodePacketType,
    /// The destination node or broadcast address.
    pub to: NodeId,
    /// The wire channel hash.
    pub channel: u32,
    /// The receive metrics, if available.
    pub rx_info: Option<StoreMeshRxInfo>,
    /// The gateway that forwarded the packet, if known.
    pub gateway: Option<NodeId>,
    /// The packet ID set by the sender.
    pub packet_id: u32,
    /// The remaining hop count.
    pub hop_limit: u32,
    /// The number of hops traveled, if known.
    pub hop_distance: Option<u32>,
    /// Whether the packet arrived through MQTT.
    pub via_mqtt: bool,
    /// Whether the same packet was seen recently.
    pub is_duplicate: bool,
}

#[derive(Default, serde::Deserialize, serde::Serialize, PartialEq, Clone)]
/// The state of a node’s announced public key.
pub enum PublicKey {
    #[default]
    /// The node has not announced a key.
    None,
    /// The public key from the node announcement.
    Key(Key),
    /// A key also announced by another node.
    Compromised(Key),
}

#[derive(Default, serde::Deserialize, serde::Serialize, PartialEq)]
/// Details announced by a node.
pub struct NodeInfoExtended {
    /// The time of the observation or packet.
    pub timestamp: DateTime<Utc>,
    /// The textual ID announced by the node.
    pub announced_node_id: String,
    /// The full name announced by the node.
    pub long_name: String,
    /// The short name announced by the node.
    pub short_name: String,
    /// The public key and its current status.
    pub pkey: PublicKey,
    /// Whether the node advertises an amateur radio license.
    pub is_licensed: bool,
    /// Whether the node reports that it cannot receive messages.
    pub is_unmessagable: Option<bool>,
}

#[derive(serde::Deserialize, serde::Serialize, PartialEq)]
/// An observation of a packet forwarded by a gateway.
pub struct GatewayInfo {
    /// The time of the observation or packet.
    pub timestamp: DateTime<Utc>,
    /// The receive metrics, if available.
    pub rx_info: Option<StoreMeshRxInfo>,
    /// The remaining hop count.
    pub hop_limit: u32,
    /// The number of hops traveled, if known.
    pub hop_distance: Option<u32>,
    /// Whether the packet arrived through MQTT.
    pub via_mqtt: bool,
    /// The packet ID set by the sender.
    pub packet_id: u32,
}

impl From<&StoredMeshPacket> for GatewayInfo {
    fn from(stored_mesh_packet: &StoredMeshPacket) -> Self {
        let rx_info = stored_mesh_packet
            .header
            .rx
            .as_ref()
            .filter(|info| {
                let rssi_outside_range =
                    info.rx_rssi > RSSI_UPPER_THRESHOLD || info.rx_rssi < RSSI_LOWER_THRESHOLD;
                let snr_outside_range =
                    info.rx_snr > SNR_UPPER_THRESHOLD || info.rx_snr < SNR_LOWER_THRESHOLD;
                !(rssi_outside_range || snr_outside_range)
            })
            .cloned();

        let hop_distance =
            if stored_mesh_packet.header.hop_start >= stored_mesh_packet.header.hop_limit {
                Some(stored_mesh_packet.header.hop_start - stored_mesh_packet.header.hop_limit)
            } else {
                None
            };

        Self {
            timestamp: stored_mesh_packet.store_timestamp,
            rx_info,
            hop_limit: stored_mesh_packet.header.hop_limit,
            hop_distance,
            via_mqtt: stored_mesh_packet.header.via_mqtt,
            packet_id: stored_mesh_packet.header.id,
        }
    }
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
/// A radio neighbor reported by a node.
pub struct NeighborInfo {
    /// The mesh address of the node.
    pub node_id: NodeId,
    /// The reported signal-to-noise ratio.
    pub snr: f32,
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
/// The client’s history and current state for a node.
pub struct NodeInfo {
    /// The mesh address of the node.
    pub node_id: NodeId,
    /// The history of node announcements.
    pub extended_info_history: Vec<NodeInfoExtended>,
    /// The history of received positions.
    pub position: Vec<Position>,
    /// An estimate made from radio observations.
    pub assumed_position: Option<geo::Point>,
    /// Measurement series by kind.
    pub telemetry: HashMap<TelemetryVariant, NodeTelemetry>,
    /// The history of packets sent by the node.
    pub packet_statistics: Vec<NodePacket>,
    /// Received packets that this node forwarded, by sender.
    pub gateway_for: HashMap<NodeId, Vec<GatewayInfo>>,
    /// The last observation from each gateway.
    pub gatewayed_by: HashMap<NodeId, GatewayInfo>,
    /// The last neighbor report and the time it arrived.
    pub neighbor_info: Option<(DateTime<Utc>, Vec<NeighborInfo>)>,
    /// The last time the node was seen on each channel.
    pub seen_in_channels: HashMap<u32, DateTime<Utc>>,
}

impl NodeInfo {
    fn push_telemetry(
        &mut self,
        timestamp: DateTime<Utc>,
        telemetry_variant: TelemetryVariant,
        value: f64,
    ) {
        let telemetry = TelemetryValue { timestamp, value };
        let telemetry_store = self.telemetry.entry(telemetry_variant).or_default();
        telemetry_store.push(telemetry);
    }

    /// Use the journal timestamp for telemetry because the node clock can be wrong.
    fn update_using_data(
        &mut self,
        stored_timestamp: DateTime<Utc>,
        data: &meshtastic::Data,
        nodebook: &NodeBook,
        is_duplicate: bool,
    ) -> crate::Result<meshtastic::PortNum> {
        match data.portnum() {
            meshtastic::PortNum::NeighborinfoApp => {
                let received_neighbor_info = meshtastic::NeighborInfo::decode(
                    data.payload.as_slice(),
                )
                .map_err(|source| crate::Error::Payload {
                    port: data.portnum(),
                    source,
                })?;

                let mut neighbor_info = Vec::new();
                for neighbor in received_neighbor_info.neighbors {
                    neighbor_info.push(NeighborInfo {
                        node_id: neighbor.node_id.into(),
                        snr: neighbor.snr,
                    });
                }
                neighbor_info.sort_by_key(|a| a.node_id);
                self.neighbor_info = Some((stored_timestamp, neighbor_info));
            }
            meshtastic::PortNum::PositionApp => {
                let mesh_position =
                    meshtastic::Position::decode(data.payload.as_slice()).map_err(|source| {
                        crate::Error::Payload {
                            port: data.portnum(),
                            source,
                        }
                    })?;

                if !is_duplicate {
                    let altitude = mesh_position
                        .altitude
                        .or(mesh_position.altitude_hae)
                        .or(mesh_position.altitude_geoidal_separation)
                        .unwrap_or_default();

                    let mut latitude = mesh_position.latitude_i() as f64 * 1e-7;
                    let mut longitude = mesh_position.longitude_i() as f64 * 1e-7;
                    let point = geo::Point::new(longitude, latitude);

                    if let Some(zone_name) = nodebook.point_in_zone(point) {
                        log::info!("Skip point in zone id: {:?}", zone_name);
                    } else {
                        let timestamp = DateTime::from_timestamp(mesh_position.timestamp as i64, 0)
                            .unwrap_or_default();

                        let precision_bounds = if mesh_position.precision_bits < 32
                            && mesh_position.precision_bits != 0
                        {
                            let fix = (1_u64 << (32 - mesh_position.precision_bits)) as f64 * 1e-7;

                            let c1 = geo::Point::new(longitude, latitude);
                            let c2 = geo::Point::new(longitude + fix, latitude + fix);
                            let center = geo::Rect::new(c1, c2).center();
                            (longitude, latitude) = center.x_y();

                            vec![c1, c2]
                        } else {
                            vec![]
                        };

                        let position = Position {
                            seq_number: mesh_position.seq_number,
                            timestamp,
                            latitude,
                            longitude,
                            altitude,
                            speed: mesh_position.ground_speed(),
                            precision_bits: mesh_position.precision_bits,
                            precision_bounds,
                        };

                        let position_unchanged = |previous: &Position, current: &Position| {
                            previous.latitude == current.latitude
                                && previous.longitude == current.longitude
                                && previous.altitude == current.altitude
                        };

                        if self.position.is_empty() {
                            self.position.push(position);
                        } else if position.timestamp == DateTime::<Utc>::default() {
                            if let Some(previous_position) = self.position.last() {
                                if !position_unchanged(previous_position, &position) {
                                    self.position.push(position);
                                }
                            } else {
                                self.position.push(position);
                            }
                        } else {
                            for (i, previous_position) in self.position.iter().rev().enumerate() {
                                if previous_position == &position {
                                    break;
                                }
                                if position_unchanged(previous_position, &position) {
                                    break;
                                }
                                if position.timestamp > previous_position.timestamp {
                                    self.position.insert(self.position.len() - i, position);
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            meshtastic::PortNum::NodeinfoApp => {
                let user = meshtastic::User::decode(data.payload.as_slice()).map_err(|source| {
                    crate::Error::Payload {
                        port: data.portnum(),
                        source,
                    }
                })?;

                let mut pkey = if !user.public_key.is_empty() {
                    PublicKey::Key(
                        Key::try_from(user.public_key)
                            .map_err(|source| crate::Error::PublicKey { source })?,
                    )
                } else {
                    PublicKey::None
                };

                if !is_duplicate {
                    if let Some(last_extended) = self.extended_info_history.last()
                        && let PublicKey::Compromised(previous_key) = last_extended.pkey
                        && PublicKey::Key(previous_key) == pkey
                    {
                        pkey = PublicKey::Compromised(previous_key);
                    }

                    let node_info_extended = NodeInfoExtended {
                        timestamp: stored_timestamp,
                        announced_node_id: user.id.clone(),
                        long_name: user.long_name,
                        short_name: user.short_name,
                        pkey,
                        is_licensed: user.is_licensed,
                        is_unmessagable: user.is_unmessagable,
                    };

                    push_statistic!(self.extended_info_history, node_info_extended);
                }
            }
            meshtastic::PortNum::TelemetryApp => {
                let telemetry =
                    meshtastic::Telemetry::decode(data.payload.as_slice()).map_err(|source| {
                        crate::Error::Payload {
                            port: data.portnum(),
                            source,
                        }
                    })?;
                let timestamp = stored_timestamp;

                if !is_duplicate {
                    match telemetry.variant.ok_or(crate::Error::EmptyTelemetry)? {
                        meshtastic::telemetry::Variant::DeviceMetrics(device_metrics) => {
                            if let Some(air_util_tx) = device_metrics.air_util_tx {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirUtilTx,
                                    air_util_tx as f64,
                                );
                            }
                            if let Some(channel_utilization) = device_metrics.channel_utilization {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::ChannelUtilization,
                                    channel_utilization as f64,
                                );
                            }
                            if let Some(voltage) = device_metrics.voltage
                                && voltage > 0.0
                            {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::Voltage,
                                    voltage as f64,
                                );
                            }
                            if let Some(battery_level) = device_metrics.battery_level
                                && battery_level < 101
                            {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::BatteryLevel,
                                    battery_level as f64,
                                );
                            }
                        }
                        meshtastic::telemetry::Variant::EnvironmentMetrics(environment_metrics) => {
                            if let Some(barometric) = environment_metrics.barometric_pressure {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::BarometricPressure,
                                    barometric as f64,
                                );
                            }
                            if let Some(temperature) = environment_metrics.temperature {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::EnvironmentTemperature,
                                    temperature as f64,
                                );
                            }
                            if let Some(lux) = environment_metrics.lux {
                                self.push_telemetry(timestamp, TelemetryVariant::Lux, lux as f64);
                            }
                            if let Some(uvlux) = environment_metrics.uv_lux {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::UVLux,
                                    uvlux as f64,
                                );
                            }
                            if let Some(iaq) = environment_metrics.iaq {
                                self.push_telemetry(timestamp, TelemetryVariant::Iaq, iaq as f64);
                            }
                            if let Some(humidity) = environment_metrics.relative_humidity {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::Humidity,
                                    humidity as f64,
                                );
                            }
                            if let Some(gas_resistance) = environment_metrics.gas_resistance {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::GasResistance,
                                    gas_resistance as f64,
                                );
                            }
                            if let Some(radiation) = environment_metrics.radiation {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::Radiation,
                                    radiation as f64,
                                );
                            }
                        }
                        meshtastic::telemetry::Variant::AirQualityMetrics(air_quality_metrics) => {
                            if let Some(pm10_standard) = air_quality_metrics.pm10_standard {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM10Standard,
                                    pm10_standard as f64,
                                );
                            }
                            if let Some(pm25_standard) = air_quality_metrics.pm25_standard {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM25Standard,
                                    pm25_standard as f64,
                                );
                            }
                            if let Some(pm100_standard) = air_quality_metrics.pm100_standard {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM100Standard,
                                    pm100_standard as f64,
                                );
                            }
                            if let Some(pm10_env) = air_quality_metrics.pm10_environmental {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM10Environmental,
                                    pm10_env as f64,
                                );
                            }
                            if let Some(pm25_env) = air_quality_metrics.pm25_environmental {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM25Environmental,
                                    pm25_env as f64,
                                );
                            }
                            if let Some(pm100_env) = air_quality_metrics.pm100_environmental {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirPM100Environmental,
                                    pm100_env as f64,
                                );
                            }
                            if let Some(part_03um) = air_quality_metrics.particles_03um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles03um,
                                    part_03um as f64,
                                );
                            }
                            if let Some(part_05um) = air_quality_metrics.particles_05um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles05um,
                                    part_05um as f64,
                                );
                            }
                            if let Some(part_10um) = air_quality_metrics.particles_10um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles10um,
                                    part_10um as f64,
                                );
                            }
                            if let Some(part_25um) = air_quality_metrics.particles_25um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles25um,
                                    part_25um as f64,
                                );
                            }
                            if let Some(part_50um) = air_quality_metrics.particles_50um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles50um,
                                    part_50um as f64,
                                );
                            }
                            if let Some(part_100um) = air_quality_metrics.particles_100um {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirParticles100um,
                                    part_100um as f64,
                                );
                            }
                            if let Some(co2) = air_quality_metrics.co2 {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirCo2,
                                    co2 as f64,
                                );
                            }
                            if let Some(co2_temperature) = air_quality_metrics.co2_temperature {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirCo2Temperature,
                                    co2_temperature as f64,
                                );
                            }
                            if let Some(co2_humidity) = air_quality_metrics.co2_humidity {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirCo2Humidity,
                                    co2_humidity as f64,
                                );
                            }
                        }
                        meshtastic::telemetry::Variant::PowerMetrics(power_metrics) => {
                            if let Some(current) = power_metrics.ch1_current {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricCurrent(1),
                                    current as f64,
                                );
                            }
                            if let Some(current) = power_metrics.ch2_current {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricCurrent(2),
                                    current as f64,
                                );
                            }
                            if let Some(current) = power_metrics.ch3_current {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricCurrent(3),
                                    current as f64,
                                );
                            }
                            if let Some(voltage) = power_metrics.ch1_voltage {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricVoltage(1),
                                    voltage as f64,
                                )
                            }
                            if let Some(voltage) = power_metrics.ch2_voltage {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricVoltage(2),
                                    voltage as f64,
                                );
                            }
                            if let Some(voltage) = power_metrics.ch3_voltage {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::PowerMetricVoltage(3),
                                    voltage as f64,
                                );
                            }
                        }
                        meshtastic::telemetry::Variant::LocalStats(local_stats) => {
                            if local_stats.air_util_tx != 0.0 {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::AirUtilTx,
                                    local_stats.air_util_tx as f64,
                                );
                            }
                            if local_stats.channel_utilization != 0.0 {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::ChannelUtilization,
                                    local_stats.channel_utilization as f64,
                                );
                            }
                            log::info!("Telemetry::LocalStats from {} ignored", self.node_id);
                        }
                        meshtastic::telemetry::Variant::HealthMetrics(health_metrics) => {
                            if let Some(heart_rate) = health_metrics.heart_bpm {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::HeartRate,
                                    heart_rate as f64,
                                );
                            }
                            if let Some(spo2) = health_metrics.sp_o2 {
                                self.push_telemetry(timestamp, TelemetryVariant::SpO2, spo2 as f64);
                            }
                            if let Some(temperature) = health_metrics.temperature {
                                self.push_telemetry(
                                    timestamp,
                                    TelemetryVariant::HealthTemperature,
                                    temperature as f64,
                                );
                            }
                        }
                        meshtastic::telemetry::Variant::HostMetrics(host_metrics) => {
                            self.push_telemetry(
                                timestamp,
                                TelemetryVariant::UptimeSeconds,
                                host_metrics.uptime_seconds as f64,
                            );

                            log::info!("Telemetry::HostMetrics from {} ignored", self.node_id);
                        }
                    }
                }
            }
            meshtastic::PortNum::PaxcounterApp => {
                let paxcount =
                    meshtastic::Paxcount::decode(data.payload.as_slice()).map_err(|source| {
                        crate::Error::Payload {
                            port: data.portnum(),
                            source,
                        }
                    })?;
                let timestamp = stored_timestamp;

                self.push_telemetry(timestamp, TelemetryVariant::PaxWifi, paxcount.wifi as f64);
                self.push_telemetry(timestamp, TelemetryVariant::PaxBLE, paxcount.ble as f64);
            }
            _ => {}
        }
        Ok(data.portnum())
    }

    /// Record a packet forwarded by this node.
    pub fn update_as_gateway(&mut self, stored_mesh_packet: &StoredMeshPacket) {
        if self.node_id != stored_mesh_packet.header.from {
            let gateway_info = stored_mesh_packet.into();

            let list = self
                .gateway_for
                .entry(stored_mesh_packet.header.from)
                .or_default();

            push_statistic!(list, gateway_info);
        }
    }

    /// Record a packet sent by this node and process its payload.
    /// Repeated copies count as duplicates for thirty minutes after reception.
    pub fn update(&mut self, stored_mesh_packet: &StoredMeshPacket, nodebook: &NodeBook) {
        let current_time = chrono::Utc::now();
        let timestamp = stored_mesh_packet.store_timestamp;
        let is_duplicate = self
            .packet_statistics
            .iter()
            .rev()
            .take_while(|v| v.timestamp > current_time - chrono::Duration::minutes(30))
            .find(|v| v.packet_id == stored_mesh_packet.header.id)
            .is_some();

        self.seen_in_channels
            .entry(stored_mesh_packet.header.channel)
            .and_modify(|v| *v = timestamp)
            .or_insert(timestamp);

        let packet_type = if let Some(data) = &stored_mesh_packet.data {
            match data {
                DataVariant::Encrypted(_) => NodePacketType::CannotDecrypt,
                DataVariant::Decrypted(_, data) => {
                    match self.update_using_data(timestamp, data, nodebook, is_duplicate) {
                        Ok(portnum) => NodePacketType::Normal(portnum.as_str_name().to_string()),
                        Err(e) => {
                            log::error!("Failed to update using data: {}", e);
                            NodePacketType::Error
                        }
                    }
                }

                DataVariant::DecryptError(_, _) => NodePacketType::Error,
            }
        } else {
            NodePacketType::Empty
        };

        if let Some(gateway) = stored_mesh_packet.gateway
            && gateway != stored_mesh_packet.header.from
        {
            self.gatewayed_by
                .entry(gateway)
                .and_modify(|v| *v = stored_mesh_packet.into())
                .or_insert_with(|| stored_mesh_packet.into());
        }

        let hop_distance =
            if stored_mesh_packet.header.hop_start >= stored_mesh_packet.header.hop_limit {
                Some(stored_mesh_packet.header.hop_start - stored_mesh_packet.header.hop_limit)
            } else {
                None
            };

        let packet = NodePacket {
            timestamp,
            packet_type,
            to: stored_mesh_packet.header.to,
            channel: stored_mesh_packet.header.channel,
            rx_info: stored_mesh_packet.header.rx.clone(),
            gateway: stored_mesh_packet.gateway,
            packet_id: stored_mesh_packet.header.id,
            hop_limit: stored_mesh_packet.header.hop_limit,
            hop_distance,
            via_mqtt: stored_mesh_packet.header.via_mqtt,
            is_duplicate,
        };

        push_statistic!(self.packet_statistics, packet);
    }
}

const RSSI_UPPER_THRESHOLD: i32 = 50;
const RSSI_LOWER_THRESHOLD: i32 = -200;
const SNR_UPPER_THRESHOLD: f32 = 30.0;
const SNR_LOWER_THRESHOLD: f32 = -200.0;
