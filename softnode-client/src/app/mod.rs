//! Softnode application state and views.

pub mod byte_node_id;
pub mod data;
mod journal;
mod journal_data;
mod map;
mod node_filter;
mod panels;
mod radio_telemetry;
pub mod settings;
mod telemetry;
mod telemetry_data;
mod telemetry_formatter;
use std::collections::HashMap;
use std::collections::HashSet;
pub mod color_generator;
pub mod node_book;
mod node_dump;
pub mod radio_center;
mod roster;
mod time_format;
mod transport;

use chrono::{DateTime, Utc};
use data::{JournalData, NodeInfo, StoredMeshPacket};
use egui::RichText;
use futures::stream::FusedStream as _;
use journal::JournalPanel;
use map::MapPanel;
use meshtastic_connect::keyring::channel::{Channel, ChannelHash};
use meshtastic_connect::keyring::{Keyring, node_id::NodeId};
use node_book::NodeBook;
use node_dump::NodeDump;
use settings::Settings;
use telemetry::Telemetry;

use crate::app::data::{DataVariant, PublicKey, TelemetryValue};
use crate::app::journal::JournalRosterPlugin;
use crate::app::map::{MapContext, MapRosterPlugin};
use crate::app::node_filter::NodeFilter;
use crate::app::radio_center::assume_position;
use crate::app::roster::{Panel, Roster};
use crate::app::telemetry_formatter::TelemetryFormatter;

#[derive(serde::Deserialize, serde::Serialize)]
/// Client settings stored between runs.
pub struct PersistentData {
    /// The node and packet filters.
    pub node_filter: NodeFilter,
    /// The display units for measurements.
    pub telemetry_formatter: TelemetryFormatter,
    /// The last open view.
    pub active_panel: Panel,
    /// The node list state.
    pub roster: Roster,
    /// The journal view state.
    pub journal: JournalPanel,
    /// The map view state.
    pub map: MapPanel,
    /// The text view state.
    pub node_dump: NodeDump,
}

#[derive(Debug, PartialEq, Eq, Hash)]
/// A channel identified by its name or hash.
pub enum ChannelPublicy {
    /// Known channel, stored in the keyring
    Famous(Channel),
    /// Keyring not contains information about this channel
    Underground(ChannelHash),
}

#[derive(Debug, Default)]
/// Packet and participant counts for a channel.
pub struct ChannelStats {
    encrypted: usize,
    decrypted: usize,
    pki_messages: usize,
    messages: usize,
    participants: HashSet<NodeId>,
}

/// The Softnode desktop and web client.
pub struct SoftNodeApp {
    journal: Vec<JournalData>,
    nodes: HashMap<NodeId, NodeInfo>,
    last_sync_point: Option<u64>,
    journal_source: String,

    map_context: MapContext,

    /// Channel statistics, indexed by channel hash
    channel_stats: HashMap<ChannelPublicy, ChannelStats>,

    /// Stored separately so layout changes do not discard saved keys.
    keyring: Keyring,
    /// Stored separately so layout changes do not discard saved annotations.
    nodebook: NodeBook,
    persistent: PersistentData,
    link: Option<transport::Link>,
    status: String,
    rtc_seed: String,
    rtc_server: String,
    rtc_offer: String,
    rtc_answer: String,
    rtc_pending: Option<futures::channel::oneshot::Sender<String>>,
    #[cfg(unix)]
    socket: String,
    #[cfg(unix)]
    send_text: meshtastic_connect::softnode::SendText,
}

impl Default for PersistentData {
    fn default() -> Self {
        Self {
            node_filter: NodeFilter::default(),
            telemetry_formatter: TelemetryFormatter::default(),
            active_panel: Panel::Journal,
            journal: JournalPanel::new(),
            roster: Default::default(),
            map: Default::default(),
            node_dump: NodeDump::new(),
        }
    }
}

impl PersistentData {
    /// Called once before the first frame.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if let Some(storage) = cc.storage {
            eframe::get_value(storage, eframe::APP_KEY).unwrap_or_default()
        } else {
            Default::default()
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
    }
}

fn default_keyring() -> Keyring {
    let mut keyring = Keyring::default();

    for channel_name in [
        "ShortTurbo",
        "ShortFast",
        "ShortSlow",
        "MediumFast",
        "MediumSlow",
        "LongFast",
        "LongModerate",
        "LongSlow",
    ] {
        keyring.add_channel_with_name(channel_name, "AQ==".try_into().unwrap());
    }

    keyring
}

impl SoftNodeApp {
    /// Create the client and load its saved settings from storage.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let keyring = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, PERSISTENT_KEYRING_KEY))
            .unwrap_or_else(default_keyring);

        let nodebook = cc
            .storage
            .and_then(|storage| eframe::get_value(storage, PERSISTENT_NODEBOOK_KEY))
            .unwrap_or_default();

        let persistent = PersistentData::new(cc);
        Self {
            journal: Default::default(),
            nodes: Default::default(),
            last_sync_point: Default::default(),
            journal_source: String::new(),
            map_context: MapContext::new(cc.egui_ctx.clone()),
            link: None,
            status: String::new(),
            rtc_seed: String::new(),
            rtc_server: String::new(),
            rtc_offer: String::new(),
            rtc_answer: String::new(),
            rtc_pending: None,
            #[cfg(unix)]
            socket: "/run/softnode/softnode.sock".into(),
            #[cfg(unix)]
            send_text: Default::default(),
            keyring,
            nodebook,
            persistent,
            channel_stats: Default::default(),
        }
    }
}

fn is_node_info(stored_mesh_packet: &StoredMeshPacket) -> bool {
    if let Some(DataVariant::Decrypted(_, ref data)) = stored_mesh_packet.data
        && data.portnum() == meshtastic_connect::meshtastic::PortNum::NodeinfoApp
    {
        return true;
    }
    false
}

/// Look for nodes that advertise the same public key.
fn find_compromised_pkeys(node_id: NodeId, nodes: &mut HashMap<NodeId, NodeInfo>) {
    let mut compromised = false;
    if let Some(PublicKey::Key(pkey)) = nodes
        .get(&node_id)
        .and_then(|v| v.extended_info_history.last().map(|v| v.pkey.clone()))
    {
        for other_node_info in nodes.values_mut() {
            if other_node_info.node_id == node_id {
                continue;
            }
            if let Some(other_extended) = other_node_info.extended_info_history.last_mut()
                && (other_extended.pkey == PublicKey::Key(pkey)
                    || other_extended.pkey == PublicKey::Compromised(pkey))
            {
                other_extended.pkey = PublicKey::Compromised(pkey);
                compromised = true;
            };
        }
    }

    if compromised {
        nodes.entry(node_id).and_modify(|node_info| {
            if let Some(extended) = node_info.extended_info_history.last_mut()
                && let PublicKey::Key(pkey) = extended.pkey
            {
                extended.pkey = PublicKey::Compromised(pkey);
            }
        });
    }
}

impl SoftNodeApp {
    fn update_data(&mut self, ctx: &egui::Context) {
        let mut data = Vec::new();
        if let Some(link) = &mut self.link {
            for _ in 0..128 {
                match link.events.try_recv() {
                    Ok(transport::Event::Offer(offer)) => self.rtc_offer = offer,
                    Ok(event) => transport::unpack(event, &mut data, &mut self.status),
                    Err(_) => break,
                }
            }
            if link.events.is_terminated() {
                self.link = None;
            }
        }
        if !data.is_empty() {
            ctx.request_repaint();
            if let Some(last_record) = data.last() {
                self.last_sync_point = Some(last_record.sequence_number);
            }
            let mut affected_nodes = Vec::new();
            let mut node_info_changed = Vec::new();

            for stored_mesh_packet in data.drain(..) {
                let node_id = stored_mesh_packet.header.from;
                let stored_mesh_packet = stored_mesh_packet.decrypt(&self.keyring);

                if let Some(gateway_id) = stored_mesh_packet.gateway {
                    let gateway_entry =
                        self.nodes
                            .entry(gateway_id)
                            .or_insert_with(|| data::NodeInfo {
                                node_id: gateway_id,
                                ..Default::default()
                            });

                    gateway_entry.update_as_gateway(&stored_mesh_packet);
                }

                let entry = self.nodes.entry(node_id).or_insert_with(|| data::NodeInfo {
                    node_id,
                    ..Default::default()
                });

                entry.update(&stored_mesh_packet, &self.nodebook);
                self.journal.push(stored_mesh_packet.clone().into());
                if is_node_info(&stored_mesh_packet) {
                    node_info_changed.push(node_id);
                }
                affected_nodes.push(node_id);
            }

            for node_id in affected_nodes {
                let assumed_position = if let Some(node_info) = self.nodes.get(&node_id) {
                    if node_info.position.is_empty()
                        && (!node_info.gateway_for.is_empty() || !node_info.gatewayed_by.is_empty())
                    {
                        assume_position(node_info, &self.nodes, &self.nodebook)
                    } else {
                        None
                    }
                } else {
                    None
                };
                self.nodes
                    .entry(node_id)
                    .and_modify(|v| v.assumed_position = assumed_position);
            }

            self.channel_stats.clear();
            for journal_item in self.journal.iter() {
                let stats_key = if let Some(channel) = self
                    .keyring
                    .info_for_channel(journal_item.from, journal_item.channel)
                {
                    ChannelPublicy::Famous(channel.clone())
                } else {
                    ChannelPublicy::Underground(journal_item.channel)
                };

                let channel_entry = self.channel_stats.entry(stats_key).or_default();
                channel_entry.messages += 1;
                channel_entry.participants.insert(journal_item.from);
                if journal_item.is_encrypted {
                    channel_entry.encrypted += 1;
                } else {
                    channel_entry.decrypted += 1;
                }
                if journal_item.is_pki {
                    channel_entry.pki_messages += 1;
                }
            }

            for node_id in node_info_changed {
                find_compromised_pkeys(node_id, &mut self.nodes);
            }
        }
    }
}

impl SoftNodeApp {
    fn prepare_journal(&mut self, source: String) {
        if self.journal_source != source {
            self.last_sync_point = None;
            self.journal.clear();
            self.nodes.clear();
            self.channel_stats.clear();
            self.journal_source = source;
        }
    }

    fn connection_ui(&mut self, ui: &mut egui::Ui) {
        #[cfg(unix)]
        {
            ui.text_edit_singleline(&mut self.socket)
                .accessible_name("Unix socket");
            if ui.button("Connect to Unix socket").clicked() {
                self.prepare_journal(format!("unix:{}", self.socket));
                self.rtc_pending = None;
                self.rtc_offer.clear();
                self.rtc_answer.clear();
                self.status = "Connecting".into();
                self.link = Some(transport::connect_ipc(
                    self.socket.clone(),
                    self.last_sync_point.unwrap_or_default(),
                    ui.ctx().clone(),
                ));
            }
            if let Some(link) = &mut self.link
                && link.can_send
            {
                ui.text_edit_singleline(&mut self.send_text.connection)
                    .accessible_name("Meshtastic connection");
                ui.text_edit_singleline(&mut self.send_text.channel)
                    .accessible_name("Meshtastic channel");
                ui.text_edit_singleline(&mut self.send_text.text)
                    .accessible_name("Message");
                if ui.button("Send").clicked() {
                    let request = meshtastic_connect::softnode::Request {
                        operation: Some(
                            meshtastic_connect::softnode::request::Operation::SendText(
                                self.send_text.clone(),
                            ),
                        ),
                    };
                    if let Err(error) = link.requests.try_send(request) {
                        self.status = error.to_string();
                    }
                }
            }
        }
        ui.collapsing("WebRTC", |ui| {
            ui.add(egui::TextEdit::singleline(&mut self.rtc_seed).password(true))
                .accessible_name("Client signing seed");
            ui.text_edit_singleline(&mut self.rtc_server)
                .accessible_name("Server public key");
            if let Ok(identity) =
                meshtastic_connect::softnode_signaling::Identity::from_seed(&self.rtc_seed)
            {
                ui.label(identity.public_key());
            }
            if ui.button("Create offer").clicked() {
                let source = format!("webrtc:{}", self.rtc_server.trim());
                let after = if self.journal_source == source {
                    self.last_sync_point.unwrap_or_default()
                } else {
                    0
                };
                match transport::rtc::connect(
                    &self.rtc_seed,
                    self.rtc_server.trim().to_owned(),
                    after,
                    ui.ctx().clone(),
                ) {
                    Ok((link, pending)) => {
                        self.prepare_journal(source);
                        self.link = Some(link);
                        self.rtc_pending = Some(pending);
                        self.rtc_offer.clear();
                        self.rtc_answer.clear();
                        self.status = "Preparing offer".into();
                    }
                    Err(error) => self.status = error.to_string(),
                }
            }
            if !self.rtc_offer.is_empty() {
                if ui.button("Copy signed offer").clicked() {
                    ui.ctx().copy_text(self.rtc_offer.clone());
                }
                ui.text_edit_multiline(&mut self.rtc_answer)
                    .accessible_name("Signed server answer");
                if ui.button("Apply answer").clicked()
                    && let Some(pending) = self.rtc_pending.take()
                    && pending.send(std::mem::take(&mut self.rtc_answer)).is_err()
                {
                    self.status = "Offer is no longer active".into();
                }
            }
        });
        if self.link.is_some() && ui.button("Disconnect").clicked() {
            self.link = None;
            self.rtc_pending = None;
            self.rtc_offer.clear();
            self.status = "Disconnected".into();
        }
    }
}

const PERSISTENT_KEYRING_KEY: &str = "keyring";
const PERSISTENT_NODEBOOK_KEY: &str = "node_book";

impl eframe::App for SoftNodeApp {
    /// Called by the framework to save state before shutdown.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, PERSISTENT_KEYRING_KEY, &self.keyring);
        eframe::set_value(storage, PERSISTENT_NODEBOOK_KEY, &self.nodebook);
        self.persistent.save(storage);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_data(ctx);
    }

    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        egui::Panel::top("top_panel").show(root_ui, |ui| {
            egui::Frame::new().inner_margin(5.0).show(ui, |ui| {
                egui::ScrollArea::horizontal()
                    .auto_shrink(true)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .selectable_label(self.persistent.roster.show, "🔍")
                                .accessible_name("Nodes")
                                .clicked()
                            {
                                self.persistent.roster.show = !self.persistent.roster.show;
                            }

                            let menu_text = match self.persistent.active_panel {
                                Panel::Journal => "Journal".into(),
                                Panel::Telemetry(_) => "Telemetry".into(),
                                Panel::Settings(_) => "Settings".into(),
                                Panel::Rssi(node_id, _) => {
                                    format!("Heard by RSSI {}", node_id)
                                }
                                Panel::Hops(node_id, _) => {
                                    format!("Hops away {}", node_id)
                                }
                                Panel::GatewayByRSSI(node_id, _) => {
                                    format!("Income RSSI ({})", node_id)
                                }
                                Panel::Map => "Map".into(),
                                Panel::GatewayByHops(node_id, _) => {
                                    format!("Income hops ({})", node_id)
                                }
                                Panel::NodeDump => "Text".into(),
                            };

                            ui.menu_button(menu_text, |ui| {
                                if ui.button("Journal").clicked() {
                                    self.persistent.active_panel = Panel::Journal;
                                    self.persistent.roster.show = false;
                                    ui.close();
                                }

                                if ui.button("Telemetry").clicked() {
                                    self.persistent.active_panel = Panel::Telemetry(Telemetry {});
                                    self.persistent.roster.show = false;
                                    ui.close();
                                }

                                if ui.button("Map").clicked() {
                                    self.persistent.active_panel = Panel::Map;
                                    self.persistent.roster.show = false;
                                    ui.close();
                                }
                            });

                            ui.menu_button("Connection", |ui| {
                                self.connection_ui(ui);
                            });
                            ui.label(&self.status);

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                                if ui
                                    .selectable_label(
                                        matches!(self.persistent.active_panel, Panel::Settings(_)),
                                        "⚙",
                                    )
                                    .accessible_name("Settings")
                                    .clicked()
                                {
                                    self.persistent.active_panel =
                                        Panel::Settings(Settings::new(&self.keyring));
                                    self.persistent.roster.show = false;
                                }

                                let fps = (1.0 / ui.ctx().input(|i| i.stable_dt)).round();
                                ui.label(RichText::new(fps.to_string()).small());
                            });
                        })
                    });
            });
        });

        let roster = &mut self.persistent.roster;
        let hide_on_action = ctx.content_rect().width() < 400.0;

        if roster.show {
            let mut map_plugin = MapRosterPlugin::new(&mut self.persistent.map);
            let mut journal_plugin = JournalRosterPlugin::new(&mut self.persistent.journal);
            egui::Panel::left("Roster").show(root_ui, |ui| {
                if let Some(next_panel) = roster.ui(
                    ui,
                    &self.persistent.telemetry_formatter,
                    vec![&mut map_plugin, &mut journal_plugin],
                    &mut self.persistent.node_filter,
                    &mut self.nodebook,
                    &self.nodes,
                    hide_on_action,
                ) {
                    self.persistent.active_panel = next_panel;
                }
            });
        }
        self.update_central_panel(root_ui);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
