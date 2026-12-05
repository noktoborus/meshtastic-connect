use duration_string::DurationString;
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, DeserializeOwned},
};
use serde_yaml_ng::{from_reader, to_writer};

use meshtastic_connect::keyring::{
    key::{K256, Key},
    node_id::NodeId,
};
use std::{
    fs::File,
    io::BufReader,
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use crate::publish;

#[derive(clap::Parser, Debug)]
#[command(version, about, long_about = None)]
pub(crate) struct Args {
    /// Path to the config file. A missing file is created with default values.
    #[arg(short, long, default_value_t = String::from("softnode.yaml"))]
    pub(crate) main_file: String,
    /// Path to the YAML file with peer and channel keys.
    #[arg(short, long, default_value_t = String::from("keys.yaml"))]
    pub(crate) keys_file: String,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct MQTTConfig {
    pub(crate) server: SocketAddr,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) topic: Vec<String>,
}

impl Default for MQTTConfig {
    fn default() -> Self {
        Self {
            server: "127.0.0.1:1883".parse().unwrap(),
            username: String::new(),
            password: String::new(),
            topic: vec!["msh".into()],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct Channel {
    pub(crate) name: String,
    pub(crate) key: Key,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct Peer {
    pub(crate) name: String,
    pub(crate) node_id: NodeId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) public_key: Option<K256>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) private_key: Option<K256>,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Hops(u16);

impl Default for Hops {
    fn default() -> Self {
        Self(3)
    }
}

impl From<Hops> for u32 {
    fn from(val: Hops) -> Self {
        val.0.into()
    }
}

impl<'de> Deserialize<'de> for Hops {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = u16::deserialize(deserializer)?;
        if value <= 7 {
            Ok(Hops(value))
        } else {
            Err(de::Error::custom("Hops must be in range 0..=7"))
        }
    }
}

#[derive(Default, Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct SoftNodeChannel {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) disable_encryption: bool,
    pub(crate) hop_start: Hops,
    pub(crate) publish: Vec<publish::Publish>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone, Copy)]
pub(crate) struct Multicast {
    /// Multicast group for join
    pub(crate) multicast: IpAddr,

    /// Interface index to send multicast packets
    pub(crate) interface: IpAddr,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone, Copy)]
pub(crate) struct Udp {
    /// Bind address for receiving multicast packets
    pub(crate) bind_address: SocketAddr,

    /// Destination address for outgoing packets.
    pub(crate) remote_address: SocketAddr,

    /// Multicast group to join, if any.
    pub(crate) join_multicast: Option<Multicast>,
}

impl Default for Udp {
    fn default() -> Self {
        Self {
            bind_address: "0.0.0.0:4403".parse().unwrap(),
            remote_address: "224.0.0.69:4403".parse().unwrap(),
            join_multicast: Some(Multicast {
                multicast: "224.0.0.69".parse().unwrap(),
                interface: "0.0.0.0".parse().unwrap(),
            }),
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub(crate) enum StreamMethod {
    /// Use the radio MQTT topic when proxying is enabled. Otherwise use the radio stream.
    Auto,

    /// Send through the radio and use its packet headers.
    Direct,

    /// Use this topic, regardless of the node settings
    Force(String),
}

impl Serialize for StreamMethod {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let value = match self {
            StreamMethod::Auto => "auto".into(),
            StreamMethod::Direct => "direct".into(),
            StreamMethod::Force(topic) => format!("force:{}", topic),
        };
        serializer.serialize_str(&value)
    }
}

impl<'de> Deserialize<'de> for StreamMethod {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        let value = match s.as_str() {
            "auto" => StreamMethod::Auto,
            "direct" => StreamMethod::Direct,
            s if s.starts_with("force:") => StreamMethod::Force(s[6..].into()),
            _ => return Err(de::Error::custom("invalid stream method")),
        };
        Ok(value)
    }
}

impl Default for StreamMethod {
    fn default() -> Self {
        StreamMethod::Force("msh".into())
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct SerialConfig {
    pub(crate) port: String,
    pub(crate) baudrate: u32,
    #[serde(default)]
    pub(crate) heartbeat_interval: DurationString,
    #[serde(default)]
    pub(crate) method: StreamMethod,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct TCPConfig {
    pub(crate) address: SocketAddr,
    #[serde(default)]
    pub(crate) heartbeat_interval: DurationString,
    #[serde(default)]
    pub(crate) method: StreamMethod,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
#[serde(rename_all = "UPPERCASE")]
pub(crate) enum SoftNodeVariant {
    Udp(Udp),
    Tcp(TCPConfig),
    Serial(SerialConfig),
    Mqtt(MQTTConfig),
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) enum TransportQuirk {
    /// Add back the hop subtracted by some receive transports.
    IncrementHopLimit,
    /// Set 'via_mqtt' flag to true in MeshPacket.
    /// Suitable for MQTT transport.
    SetViaMQTT,
    /// Set 'via_mqtt' flag to false in MeshPacket.
    UnsetViaMQTT,
    /// Set an unset hop start to seven when the hop limit is seven.
    FixupHopStartIf0,
    /// Drop value in `next_hop` field
    DropNextHop,
    /// Drop value in `relay_node` field
    DropRelayNode,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct TransportQuirks {
    pub(crate) input: Vec<TransportQuirk>,
    pub(crate) output: Vec<TransportQuirk>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct SoftNodeTransport {
    pub(crate) name: String,
    pub(crate) quirks: TransportQuirks,
    #[serde(flatten)]
    pub(crate) variant: SoftNodeVariant,
}

impl Default for SoftNodeTransport {
    fn default() -> Self {
        Self {
            name: "UDP Multicast".to_string(),
            quirks: TransportQuirks {
                input: vec![TransportQuirk::IncrementHopLimit],
                output: vec![],
            },
            variant: SoftNodeVariant::Udp(Udp::default()),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct IpcConfig {
    pub(crate) socket: std::path::PathBuf,
    #[serde(default)]
    pub(crate) users: std::collections::BTreeMap<u32, IpcAccess>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct IpcAccess {
    #[serde(default)]
    pub(crate) read: bool,
    #[serde(default)]
    pub(crate) send: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct RtcConfig {
    pub(crate) server_seed: String,
    #[serde(default)]
    pub(crate) clients: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct SoftNodeConfig {
    pub(crate) transport: Vec<SoftNodeTransport>,
    #[serde(default)]
    pub(crate) ipc: Option<IpcConfig>,
    #[serde(default)]
    pub(crate) rtc: Option<RtcConfig>,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) short_name: String,
    #[serde(default)]
    pub(crate) node_id: NodeId,
    #[serde(default)]
    pub(crate) private_key: K256,
    #[serde(default)]
    pub(crate) public_key: K256,
    #[serde(default)]
    pub(crate) default_channel: String,
    #[serde(default)]
    pub(crate) channels: Vec<SoftNodeChannel>,
}

impl Default for SoftNodeConfig {
    fn default() -> Self {
        let private_key = K256::default();
        let public_key = private_key.public_key();

        Self {
            ipc: None,
            rtc: None,
            transport: vec![Default::default()],
            name: "SoftNode".to_string(),
            short_name: "SFTN".to_string(),
            node_id: NodeId::default(),
            private_key,
            public_key,
            default_channel: "LongFast".into(),
            channels: vec![SoftNodeChannel {
                name: "LongFast".into(),
                disable_encryption: false,
                hop_start: Hops(7),
                publish: vec![
                    publish::Publish::NodeInfo(publish::PublishNodeInfo {
                        interval: Duration::from_secs(900).into(),
                        ..Default::default()
                    }),
                    publish::Publish::Position(publish::PublishPosition {
                        interval: Duration::from_secs(900).into(),
                        lat: 0.0,
                        lon: 0.0,
                        alt: 0,
                    }),
                ],
            }],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct KeyringConfig {
    pub(crate) channels: Vec<Channel>,
    pub(crate) peers: Vec<Peer>,
}

impl Default for KeyringConfig {
    fn default() -> Self {
        Self {
            channels: vec![Channel {
                name: "LongFast".into(),
                key: "AQ==".try_into().unwrap(),
            }],
            peers: vec![],
        }
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Clone)]
pub(crate) struct Config {
    pub(crate) soft_node: SoftNodeConfig,
    pub(crate) keys: KeyringConfig,
}

pub(crate) fn config_write<T>(path: &str, config: &T) -> crate::error::Result<()>
where
    T: Serialize,
{
    use crate::error::Error;

    println!("Try to write {path}");
    let file = File::create(path).map_err(|source| Error::Create {
        path: path.into(),
        source,
    })?;
    to_writer(file, config).map_err(|source| Error::Write {
        path: path.into(),
        source,
    })?;
    println!("... ok");
    Ok(())
}

pub(crate) fn config_read<T>(path: &str) -> crate::error::Result<Option<T>>
where
    T: DeserializeOwned,
{
    use crate::error::Error;

    println!("Try to read {path}");
    match File::open(path) {
        Ok(file) => from_reader(BufReader::new(file))
            .map(Some)
            .map_err(|source| Error::Parse {
                path: path.into(),
                source,
            }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(Error::Open {
            path: path.into(),
            source,
        }),
    }
}

pub(crate) fn load_config(args: &Args) -> Option<Config> {
    let soft_node = match config_read::<SoftNodeConfig>(&args.main_file) {
        Ok(soft_node_or_not) => {
            if let Some(soft_node) = soft_node_or_not {
                let public_key = soft_node.private_key.public_key();
                if soft_node.public_key != public_key {
                    println!(
                        "Public key does not match private key. Should be {}",
                        public_key
                    );
                }
                Some(soft_node)
            } else {
                println!("Connection config not found, write default");
                let soft_node = Default::default();
                if let Err(e) = config_write(&args.main_file, &soft_node) {
                    println!("Failed to write default connection config: {}", e);
                }
                Some(soft_node)
            }
        }
        Err(e) => {
            println!("Failed to parse {}: {}", args.main_file, e);
            None
        }
    };

    let keys = match config_read::<KeyringConfig>(&args.keys_file) {
        Ok(keys_or_not) => {
            if let Some(keys) = keys_or_not {
                println!("Keys config loaded");
                Some(keys)
            } else {
                println!("Key config not loaded, write default");
                let keys = Default::default();
                if let Err(e) = config_write(&args.keys_file, &keys) {
                    println!("Failed to write default key config: {}", e);
                }
                Some(keys)
            }
        }
        Err(e) => {
            println!("Failed to parse {}: {}", args.keys_file, e);
            None
        }
    };

    match (soft_node, keys) {
        (Some(soft_node), Some(keys)) => Some(Config { soft_node, keys }),
        _ => {
            println!("Soft node config not loaded");
            None
        }
    }
}
