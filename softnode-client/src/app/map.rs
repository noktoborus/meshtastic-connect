mod points;
use points::MapPointsPlugin;

use std::{collections::HashMap, fmt::Display};

use chrono::{DateTime, Utc};
use egui::{Align2, Button, Color32, Context, FontId, Pos2, Rect, Vec2};
use geo::{Distance, Haversine};
use meshtastic_connect::keyring::node_id::NodeId;
use walkers::{
    HttpOptions, HttpSource, MapMemory, Palette, StyledSources, Waymark, lon_lat,
    sources::OpenFreeMap,
};

use walkers_extras::{LabeledSymbol, LabeledSymbolStyle, Place, Symbol};

use crate::app::time_format::format_timediff;
use crate::app::{
    Panel, color_generator,
    data::{GatewayInfo, NodeInfo, Position, TelemetryVariant},
    node_book::{IgnoreZone, NodeAnnotation, NodeBook, ZoneId},
};
use crate::app::{node_filter::NodeFilter, roster};

pub struct MapContext {
    tiles: StyledSources,
    dark_mode: bool,
}

impl MapContext {
    pub fn new(egui_ctx: Context) -> Self {
        let dark_mode = egui_ctx.theme() == egui::Theme::Dark;
        let source = HttpSource::new(OpenFreeMap, HttpOptions::default(), egui_ctx.clone());
        Self {
            tiles: StyledSources::new(Self::style(dark_mode), egui_ctx)
                .with_tiled_source("openmaptiles", source),
            dark_mode,
        }
    }

    fn style(dark_mode: bool) -> walkers::Style {
        let palette = if dark_mode {
            Palette::dark()
        } else {
            Palette::light()
        };
        Waymark::new(palette).build()
    }

    fn set_dark_mode(&mut self, dark_mode: bool) {
        if self.dark_mode != dark_mode {
            self.tiles.set_style(Self::style(dark_mode));
            self.dark_mode = dark_mode;
        }
    }
}

#[derive(Debug, serde::Deserialize, serde::Serialize, PartialEq, Clone, Copy)]
struct NewZoneInfo {
    center: geo::Point,
    radius_meters: f32,
}

impl NewZoneInfo {
    pub fn new(center: geo::Point, radius_meters: f32) -> Self {
        Self {
            center,
            radius_meters,
        }
    }
}

#[derive(Debug, serde::Deserialize, serde::Serialize, PartialEq, Clone, Copy)]
enum MemorySelection {
    Node(NodeId),
    Zone(ZoneId),
    NewZone(NewZoneInfo),
}

#[derive(Debug, serde::Deserialize, serde::Serialize, PartialEq, Clone)]
struct TracksConfig {
    enabled: bool,
    stroke: egui::Stroke,
}

impl Default for TracksConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            stroke: egui::Stroke::new(1.0, Color32::BROWN),
        }
    }
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct Memory {
    gateway_connections: GatewayConnections,
    selection: Option<MemorySelection>,
    display_assumed_positions: bool,
    display_tracks: DisplayTracks,
    hide_labels: bool,
    selected_tracks: HashMap<NodeId, TracksConfig>,
    bounding_box: Option<[walkers::Position; 2]>,
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
pub struct MapPanel {
    map_memory: MapMemory,
    memory: Memory,
}

fn fix_or_position(
    nodebook: &NodeBook,
    node_id: NodeId,
    positions: &[Position],
) -> Option<walkers::Position> {
    nodebook
        .node_get(&node_id)
        .and_then(|annotation| annotation.position)
        .or_else(|| {
            positions
                .last()
                .map(|pos| lon_lat(pos.longitude, pos.latitude))
        })
}

impl MapPanel {
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        map_context: &mut MapContext,
        node_filter: &mut NodeFilter,
        nodes: &HashMap<NodeId, NodeInfo>,
        nodebook: &mut NodeBook,
    ) {
        {
            map_context.set_dark_mode(ui.visuals().dark_mode);
            for attribution in map_context.tiles.attributions() {
                ui.hyperlink_to(attribution.text, attribution.url);
            }
            let map_nodes = MapPointsPlugin::new(node_filter, nodes, &mut self.memory, nodebook);
            let map = walkers::Map::new(None, &mut self.map_memory, lon_lat(17.03664, 51.09916))
                .with_layer(&mut map_context.tiles, 1.0)
                .with_plugin(map_nodes);
            ui.add(map);
        }

        if let Some(bbox) = self.memory.bounding_box {
            node_filter.set_bbox(bbox);
        }
    }
}

pub struct MapRosterPlugin<'a> {
    map: &'a mut MapPanel,
}

impl<'a> MapRosterPlugin<'a> {
    pub fn new(map: &'a mut MapPanel) -> Self {
        Self { map }
    }
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize, PartialEq)]
enum GatewayConnections {
    #[default]
    Incoming,
    Outgoing,
}

impl Display for GatewayConnections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GatewayConnections::Incoming => write!(f, "Incoming"),
            GatewayConnections::Outgoing => write!(f, "Outgoing"),
        }
    }
}

#[derive(Debug, Default, serde::Deserialize, serde::Serialize, PartialEq)]
enum DisplayTracks {
    #[default]
    All,
    OnlySelected,
}

impl Display for DisplayTracks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DisplayTracks::All => write!(f, "All"),
            DisplayTracks::OnlySelected => write!(f, "Only selected"),
        }
    }
}

impl<'a> roster::Plugin for MapRosterPlugin<'a> {
    fn node_is_selected(&self, node_info: &NodeInfo) -> roster::Selection {
        if let Some(MemorySelection::Node(node_id)) = self.map.memory.selection {
            if node_id == node_info.node_id {
                return roster::Selection::Primary;
            } else {
                return roster::Selection::Secondary;
            }
        }
        roster::Selection::None
    }

    fn node_is_dropped(&self, node_info: &NodeInfo) -> bool {
        if let Some(MemorySelection::Node(node_id)) = self.map.memory.selection {
            if node_id == node_info.node_id {
                return false;
            } else {
                return !(node_info.gateway_for.contains_key(&node_id)
                    || node_info.gatewayed_by.contains_key(&node_id));
            }
        }

        false
    }

    fn panel_header_ui(
        &mut self,
        ui: &mut egui::Ui,
        nodebook: &mut NodeBook,
    ) -> roster::PanelCommand {
        ui.collapsing("Map settings", |ui| {
            egui::ComboBox::from_label("gateway connections")
                .selected_text(self.map.memory.gateway_connections.to_string())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.map.memory.gateway_connections,
                        GatewayConnections::Incoming,
                        GatewayConnections::Incoming.to_string(),
                    );
                    ui.selectable_value(
                        &mut self.map.memory.gateway_connections,
                        GatewayConnections::Outgoing,
                        GatewayConnections::Outgoing.to_string(),
                    );
                });
            ui.checkbox(
                &mut self.map.memory.display_assumed_positions,
                "Display assumed positions",
            );
            ui.checkbox(&mut self.map.memory.hide_labels, "Hide node's labels");
            egui::ComboBox::from_label("tracks")
                .selected_text(self.map.memory.display_tracks.to_string())
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.map.memory.display_tracks,
                        DisplayTracks::All,
                        "All",
                    );
                    ui.selectable_value(
                        &mut self.map.memory.display_tracks,
                        DisplayTracks::OnlySelected,
                        "Only selected",
                    );
                });
        });
        ui.collapsing("GNSS Spoofing Zones", |ui| {
            if let Some(MemorySelection::NewZone(zone)) = self.map.memory.selection {
                let label =
                    egui::RichText::new(format!(
                        "{:.6} {:.6} {:.2} m",
                        zone.center.x(),  zone.center.y(), zone.radius_meters));
                ui.label(label);

                if ui.button("CANCEL").clicked() {
                    self.map.memory.selection = None;
                }
            } else {
                if ui.button("ADD").clicked() {
                    self.map.memory.selection = Some(MemorySelection::NewZone(NewZoneInfo::new(geo::Point::default(), 0.0)));
                }
            }
            let mut delete = None;
            for (zone_id, zone) in nodebook.zones_list_mut() {
                let selected = matches!(self.map.memory.selection, Some(selection) if selection == MemorySelection::Zone(zone_id));

                let label = egui::RichText::new(zone.name.clone());
                let label = if selected {
                    label.strong()
                } else {
                    label
                };
                ui.label(label);
                ui.horizontal(|ui| {
                    if ui.button("EDIT").clicked() {
                        self.map
                            .map_memory
                            .center_at(zone.center);
                        self.map.memory.selection = Some(MemorySelection::Zone(zone_id));
                    }
                    if ui.button("DEL").clicked() {
                        delete = Some(zone_id);
                    }
                });

                let label =
                    egui::RichText::new(format!(
                        "{:.6} {:.6} {:.2} m",
                        zone.center.x(), zone.center.y(), zone.radius_meters));
                if ui.label(label).clicked() {
                    self.map
                        .map_memory
                        .center_at(zone.center);
                }
            }
            if let Some(zone_id) = delete {
                nodebook.remove_zone(zone_id);
            }
        });

        roster::PanelCommand::Nothing
    }

    fn panel_node_ui(
        &mut self,
        ui: &mut egui::Ui,
        node_info: &NodeInfo,
        nodebook: &mut NodeBook,
    ) -> roster::PanelCommand {
        if node_info.position.len() > 1 {
            ui.push_id(node_info.node_id, |ui| {
                ui.collapsing(
                    format!("Tracks ({} points)", node_info.position.len()),
                    |ui| {
                        if let Some(tracks_config) =
                            self.map.memory.selected_tracks.get_mut(&node_info.node_id)
                        {
                            ui.checkbox(&mut tracks_config.enabled, "Show on map");
                            ui.add(&mut tracks_config.stroke);
                        } else {
                            let mut enabled = false;
                            ui.checkbox(&mut enabled, "Show on map");

                            if enabled {
                                self.map
                                    .memory
                                    .selected_tracks
                                    .insert(node_info.node_id, TracksConfig::default());
                            }
                        }
                    },
                );
            });
        }

        if let Some(position) = fix_or_position(nodebook, node_info.node_id, &node_info.position)
            .or(node_info.assumed_position)
        {
            if nodebook.node_get(&node_info.node_id).is_some() && ui.button("Move").clicked() {
                nodebook.node_remove(&node_info.node_id);
            }
            let text = if nodebook
                .node_get(&node_info.node_id)
                .map(|v| v.position.is_some())
                .unwrap_or(false)
            {
                "Go to position (fixed)".to_string()
            } else if let Some(last_position) = node_info.position.last() {
                format!("Go to position ({} bits)", last_position.precision_bits)
            } else if node_info.assumed_position.is_some() {
                "Go to position (assumed)".to_string()
            } else {
                "Go to position".to_string()
            };
            if ui.button(text).clicked() {
                self.map.memory.selection = Some(MemorySelection::Node(node_info.node_id));
                self.map.map_memory.center_at(position);
                return roster::PanelCommand::NextPanel(Panel::Map);
            }
        } else {
            if ui.button("Set position").clicked() {
                self.map.memory.selection = Some(MemorySelection::Node(node_info.node_id));
                return roster::PanelCommand::NextPanel(Panel::Map);
            }
        }

        roster::PanelCommand::Nothing
    }
}

fn circle_radius(gateway_for: usize) -> f32 {
    const MIN: f32 = 15.0;
    const MAX: f32 = 26.0;
    const UPPER_NODES_LIMIT: usize = 100;

    if gateway_for >= UPPER_NODES_LIMIT {
        MAX
    } else {
        MIN + (gateway_for as f32 / UPPER_NODES_LIMIT as f32) * (MAX - MIN)
    }
}

fn width_by_rssi(rssi: i32) -> f32 {
    const RSSI_RANGE: [i32; 2] = [-120, 10];
    const WIDTH_RANGE: [f32; 2] = [2.0, 12.0];

    if rssi <= RSSI_RANGE[0] {
        WIDTH_RANGE[0]
    } else if rssi >= RSSI_RANGE[1] {
        WIDTH_RANGE[1]
    } else {
        WIDTH_RANGE[0]
            + ((rssi - RSSI_RANGE[0]) as f32 / (RSSI_RANGE[1] - RSSI_RANGE[0]) as f32)
                * (WIDTH_RANGE[1] - WIDTH_RANGE[0])
    }
}

fn opaque_by_timedelta(current_datetime: DateTime<Utc>, remote_datetime: DateTime<Utc>) -> f32 {
    const RANGE: [f32; 2] = [0.0, 1.0];
    const TIME_HOURS_LIMIT: i64 = 24;

    if current_datetime > remote_datetime {
        let diff = remote_datetime - current_datetime;
        let hours_diff = diff.num_hours();

        if hours_diff == 0 {
            RANGE[1]
        } else if hours_diff > TIME_HOURS_LIMIT {
            RANGE[0]
        } else {
            RANGE[1] - (hours_diff as f32 / TIME_HOURS_LIMIT as f32)
        }
    } else {
        RANGE[1]
    }
}

fn opaque_width(
    current_datetime: DateTime<Utc>,
    gateway_info: Option<&GatewayInfo>,
    base_color: Color32,
) -> (f32, Color32) {
    if let Some(gateway_info) = gateway_info {
        let opaque = opaque_by_timedelta(current_datetime, gateway_info.timestamp);
        let color = base_color.gamma_multiply(opaque);
        let width = if let Some(rx_info) = &gateway_info.rx_info {
            width_by_rssi(rx_info.rx_rssi)
        } else {
            1.0
        };
        (width, color)
    } else {
        (1.0, base_color)
    }
}

fn draw_connection(
    ui: &mut egui::Ui,
    onscreen_position: Pos2,
    other_onscreen_position: Pos2,
    current_datetime: DateTime<Utc>,
    gateway_info: Option<&GatewayInfo>,
    color: Color32,
) {
    let stroke = opaque_width(current_datetime, gateway_info, color);
    let distance = onscreen_position.distance(other_onscreen_position);
    let dash_count = gateway_info
        .and_then(|gateway_info| {
            gateway_info
                .hop_distance
                .map(|hop_distance| hop_distance + 1)
        })
        .unwrap_or(15);
    let gap_length = 15.0;
    let dash_length = (distance / dash_count as f32) - 15.0;

    let shape = egui::Shape::dashed_line(
        &[onscreen_position, other_onscreen_position],
        stroke,
        dash_length,
        gap_length,
    );

    ui.painter().add(shape);
}
