//! Draw and select nodes, tracks, and zones on the map.

use super::*;

pub(super) struct MapPointsPlugin<'a> {
    node_filter: &'a NodeFilter,
    nodes: &'a HashMap<NodeId, NodeInfo>,
    memory: &'a mut Memory,
    nodebook: &'a mut NodeBook,
    color_generator: color_generator::ColorGenerator,
}

impl<'a> MapPointsPlugin<'a> {
    pub fn new(
        node_filter: &'a NodeFilter,
        nodes: &'a HashMap<NodeId, NodeInfo>,
        memory: &'a mut Memory,
        nodebook: &'a mut NodeBook,
    ) -> Self {
        Self {
            node_filter,
            nodes,
            memory,
            nodebook,
            color_generator: Default::default(),
        }
    }
}

fn get_telemetry_label(node_info: &NodeInfo) -> String {
    [
        TelemetryVariant::EnvironmentTemperature,
        TelemetryVariant::Humidity,
        TelemetryVariant::Lux,
        TelemetryVariant::BarometricPressure,
        TelemetryVariant::Radiation,
    ]
    .iter()
    .map(|variant| {
        node_info.telemetry.get(variant).and_then(|list_or_none| {
            list_or_none.values.last().and_then(|value| match variant {
                TelemetryVariant::EnvironmentTemperature => Some(format!("{:.2} °C", value.value)),
                TelemetryVariant::Humidity => Some(format!("{:.2}%", value.value)),
                TelemetryVariant::Lux => Some(format!("{:.2} lx", value.value)),
                TelemetryVariant::BarometricPressure => Some(format!("{:.2} hPa", value.value)),
                TelemetryVariant::Radiation => Some(format!("{:.2} μSv/h", value.value)),
                _ => None,
            })
        })
    })
    .filter(|v| v.is_some())
    .flatten()
    .fold(String::new(), |a, b| a + b.as_str() + "\n")
}

impl<'a> MapPointsPlugin<'a> {
    const SYMBOL_SIZE_SELECT_FACTOR: f32 = 1.8;

    fn draw_radiated_connections(
        self: &mut Box<Self>,
        ui: &mut egui::Ui,
        onscreen_position: Pos2,
        node_id: NodeId,
        projector: &walkers::Projector<'_>,
        current_datetime: DateTime<Utc>,
    ) -> Vec<NodeId> {
        let mut not_on_map_nodes = Vec::new();
        for (gateway_info, gateway_node_info, other_mesh_position) in self
            .node_filter
            .seeker_for(self.nodes, self.nodebook)
            .map(|node_info| {
                node_info.gateway_for.get(&node_id).map(|gateway_info| {
                    (
                        gateway_info.last(),
                        node_info,
                        fix_or_position(self.nodebook, node_info.node_id, &node_info.position),
                    )
                })
            })
            .filter(|v| v.is_some())
            .flatten()
        {
            let assumed_position = if self.memory.display_assumed_positions {
                gateway_node_info.assumed_position
            } else {
                None
            };

            if let Some(other_position) = other_mesh_position.or(assumed_position) {
                draw_connection(
                    ui,
                    onscreen_position,
                    projector.project(other_position).to_pos2(),
                    current_datetime,
                    gateway_info,
                    self.color_generator.next_color(),
                );
            } else {
                not_on_map_nodes.push(node_id);
            }
        }
        not_on_map_nodes
    }

    fn draw_received_connections(
        self: &mut Box<Self>,
        ui: &mut egui::Ui,
        gateway_onscreen_position: Pos2,
        gateway_node_info: &'a NodeInfo,
        projector: &walkers::Projector<'_>,
        current_datetime: DateTime<Utc>,
    ) -> Vec<NodeId> {
        let mut not_on_map_nodes = Vec::new();
        for (node_id, gateway_info) in gateway_node_info.gateway_for.iter() {
            let connection_color = self.color_generator.next_color();
            if let Some(node_info) = self.nodes.get(node_id) {
                if !self.node_filter.matches(
                    node_info,
                    self.nodes,
                    self.nodebook.node_get(&node_info.node_id),
                ) {
                    not_on_map_nodes.push(*node_id);
                    continue;
                }
                let other_mesh_position =
                    fix_or_position(self.nodebook, node_info.node_id, &node_info.position);

                let assumed_position = if self.memory.display_assumed_positions {
                    node_info.assumed_position
                } else {
                    None
                };

                if let Some(other_position) = other_mesh_position.or(assumed_position) {
                    draw_connection(
                        ui,
                        gateway_onscreen_position,
                        projector.project(other_position).to_pos2(),
                        current_datetime,
                        gateway_info.last(),
                        connection_color,
                    );
                } else {
                    not_on_map_nodes.push(*node_id);
                }
            }
        }
        not_on_map_nodes
    }

    fn draw_other_nodes(
        &self,
        ui: &mut egui::Ui,
        projector: &walkers::Projector<'_>,
        selected_node_position: Option<walkers::Position>,
        selected_node_info: &'a NodeInfo,
        selected_is_gateway: bool,
        current_datetime: DateTime<Utc>,
    ) {
        for other_node_info in self.node_filter.seeker_for(self.nodes, self.nodebook) {
            if other_node_info.node_id == selected_node_info.node_id {
                continue;
            }

            let mesh_position = fix_or_position(
                self.nodebook,
                other_node_info.node_id,
                &other_node_info.position,
            );
            let assumed_position = if self.memory.display_assumed_positions {
                other_node_info.assumed_position
            } else {
                None
            };

            if let Some(position) = mesh_position.or(assumed_position) {
                let symbol_size = circle_radius(other_node_info.gateway_for.len());
                let possible_gateway_info = if selected_is_gateway {
                    selected_node_info
                        .gateway_for
                        .get(&other_node_info.node_id)
                        .and_then(|v| v.last())
                } else {
                    self.nodes.get(&other_node_info.node_id).and_then(|v| {
                        v.gateway_for
                            .get(&selected_node_info.node_id)
                            .and_then(|v| v.last())
                    })
                };
                let (symbol_label, label) = if !self.memory.hide_labels
                    && let Some(gateway_info) = possible_gateway_info
                {
                    let (label, symbol) = if let Some(distance) = gateway_info.hop_distance {
                        (format!("Hops away: {}", distance), distance.to_string())
                    } else {
                        (String::new(), "👤".to_string())
                    };

                    let label = if gateway_info.via_mqtt {
                        if label.is_empty() {
                            "via MQTT".to_string()
                        } else {
                            format!("{} via MQTT", label)
                        }
                    } else {
                        label
                    };

                    let label = gateway_info
                        .rx_info
                        .as_ref()
                        .map(|rx_info| {
                            format!(
                                "RSSI: {}\nSNR: {}\n{}",
                                rx_info.rx_rssi, rx_info.rx_snr, label
                            )
                        })
                        .unwrap_or(label);

                    let label = format_timediff(gateway_info.timestamp, current_datetime)
                        .map(|v| format!("{}\n{}", label, v))
                        .unwrap_or(label);

                    let label = if let Some(some_mesh_position) = selected_node_position {
                        let title = if mesh_position.is_none() {
                            "Distance?"
                        } else {
                            "Distance"
                        };
                        let distance = Haversine.distance(some_mesh_position, position);
                        if distance > 1000.0 {
                            format!("{}\n{}: {:.3} km", label, title, distance / 1000.0)
                        } else {
                            format!("{}\n{}: {:.2} m", label, title, distance)
                        }
                    } else {
                        label
                    };

                    let label = other_node_info
                        .extended_info_history
                        .last()
                        .map(|extended_info| {
                            format!(
                                "{}\n{}\n{}",
                                label, extended_info.short_name, other_node_info.node_id
                            )
                        })
                        .unwrap_or(format!("{}\n{}", label, other_node_info.node_id));

                    (symbol, label)
                } else {
                    ("👤".to_string(), "".to_string())
                };

                let symbol_background = if mesh_position.is_none() {
                    Color32::LIGHT_BLUE.gamma_multiply(0.6)
                } else {
                    Color32::WHITE.gamma_multiply(0.6)
                };
                let symbol = if other_node_info.gateway_for.is_empty() {
                    Some(Symbol::TwoCorners(symbol_label))
                } else {
                    Some(Symbol::Circle(symbol_label))
                };

                LabeledSymbol {
                    position,
                    label,
                    symbol,
                    style: LabeledSymbolStyle {
                        label_corner_radius: 10.0,
                        symbol_size,
                        symbol_background,
                        ..Default::default()
                    },
                }
                .draw(ui, projector);
            }
        }
    }

    /// Draw connections behind nodes and show the selected node last.
    fn draw_selected(
        self: &mut Box<Self>,
        ui: &mut egui::Ui,
        response: &egui::Response,
        projector: &walkers::Projector<'_>,
        node_info: &'a NodeInfo,
        clicked_pos: Option<Pos2>,
    ) {
        let is_gateway = !node_info.gateway_for.is_empty();
        let display_gatewayed_connections =
            is_gateway && self.memory.gateway_connections == GatewayConnections::Incoming;
        let current_datetime = chrono::Utc::now();
        let mesh_position = fix_or_position(self.nodebook, node_info.node_id, &node_info.position);
        let assumed_position = self
            .memory
            .display_assumed_positions
            .then_some(node_info.assumed_position)
            .flatten();
        let position = mesh_position.unwrap_or(
            assumed_position
                .unwrap_or_else(|| projector.unproject(response.rect.center().to_vec2())),
        );
        let symbol_size = circle_radius(node_info.gateway_for.len());
        let onscreen_position = projector.project(position).to_pos2();
        if let Some(clicked_pos) = clicked_pos
            && clicked_pos.distance(onscreen_position)
                < symbol_size * Self::SYMBOL_SIZE_SELECT_FACTOR
        {
            self.memory.selection = Some(MemorySelection::Node(node_info.node_id));
        }

        let not_landed_nodes = if display_gatewayed_connections {
            self.draw_received_connections(
                ui,
                onscreen_position,
                node_info,
                projector,
                current_datetime,
            )
        } else {
            self.draw_radiated_connections(
                ui,
                onscreen_position,
                node_info.node_id,
                projector,
                current_datetime,
            )
        };

        self.draw_other_nodes(
            ui,
            projector,
            mesh_position,
            node_info,
            display_gatewayed_connections,
            current_datetime,
        );

        let label = if self.memory.hide_labels {
            String::new()
        } else {
            let label = if let Some(extended_info) = node_info.extended_info_history.last() {
                format!("{}\n{}", extended_info.short_name, node_info.node_id)
            } else {
                node_info.node_id.to_string()
            };

            let label = if display_gatewayed_connections {
                let timestamp = node_info
                    .gateway_for
                    .values()
                    .filter_map(|gateway_info| gateway_info.last().map(|v| v.timestamp))
                    .max();

                timestamp
                    .and_then(|timestamp| {
                        format_timediff(timestamp, current_datetime)
                            .map(|timediff_label| format!("{}\n{}", timediff_label, label))
                    })
                    .unwrap_or(label)
            } else {
                node_info
                    .packet_statistics
                    .last()
                    .and_then(|v| {
                        format_timediff(v.timestamp, current_datetime)
                            .map(|v| format!("{}\n{}", v, label))
                    })
                    .unwrap_or(label)
            };

            if display_gatewayed_connections {
                if !not_landed_nodes.is_empty() {
                    format!(
                        "Heared nodes: {}\nNowhere nodes: {}\n{}",
                        node_info.gateway_for.len(),
                        not_landed_nodes.len(),
                        label
                    )
                } else {
                    format!("Heared nodes: {}\n{}", node_info.gateway_for.len(), label)
                }
            } else {
                if !not_landed_nodes.is_empty() {
                    format!("Nowhere gateways: {}\n{}", not_landed_nodes.len(), label)
                } else {
                    label
                }
            }
        };
        let symbol_background = Color32::RED.gamma_multiply(0.6);
        let symbol = if is_gateway {
            Some(Symbol::Circle("👤".into()))
        } else {
            Some(Symbol::TwoCorners("👤".into()))
        };

        if mesh_position.is_none() {
            let buttons_position = Pos2::new(onscreen_position.x, onscreen_position.y - 20.0);
            if ui
                .put(
                    Rect::from_center_size(buttons_position, Vec2::new(140., 20.)),
                    Button::new("Put here"),
                )
                .clicked()
            {
                self.nodebook
                    .node(node_info.node_id)
                    .and_modify(|v| {
                        v.position = Some(position);
                    })
                    .or_insert(NodeAnnotation {
                        position: Some(position),
                    });
            };
        }

        LabeledSymbol {
            position,
            label,
            symbol,
            style: LabeledSymbolStyle {
                label_corner_radius: 10.0,
                symbol_size,
                symbol_background,
                ..Default::default()
            },
        }
        .draw(ui, projector);
    }

    /// Draw the nodes when there is no selection.
    fn draw_regular(
        self: &mut Box<Self>,
        ui: &mut egui::Ui,
        zoom: f64,
        projector: &walkers::Projector<'_>,
        clicked_pos: Option<Pos2>,
    ) {
        for node_info in self.node_filter.seeker_for(self.nodes, self.nodebook) {
            let is_gateway = !node_info.gateway_for.is_empty();
            let mesh_position =
                fix_or_position(self.nodebook, node_info.node_id, &node_info.position);
            let assumed_position = if self.memory.display_assumed_positions {
                node_info.assumed_position
            } else {
                None
            };

            if let Some(position) = mesh_position.or(assumed_position) {
                let symbol_size = circle_radius(node_info.gateway_for.len());
                let onscreen_position = projector.project(position).to_pos2();
                if let Some(clicked_pos) = clicked_pos
                    && clicked_pos.distance(onscreen_position)
                        < symbol_size * Self::SYMBOL_SIZE_SELECT_FACTOR
                {
                    self.memory.selection = Some(MemorySelection::Node(node_info.node_id));
                    ui.ctx().request_repaint();
                    return;
                }

                let label = if self.memory.hide_labels {
                    String::new()
                } else {
                    let label = if is_gateway && zoom > 5.0 || zoom > 10.0 {
                        if let Some(extended_info) = node_info.extended_info_history.last() {
                            format!("{}\n{}", extended_info.short_name, node_info.node_id)
                        } else {
                            node_info.node_id.to_string()
                        }
                    } else {
                        String::new()
                    };

                    if zoom > 12.0 {
                        let telemetry_label = get_telemetry_label(node_info);

                        if telemetry_label.is_empty() {
                            label
                        } else {
                            format!("{}\n{}", telemetry_label, label)
                        }
                    } else {
                        label
                    }
                };

                let symbol_background = if mesh_position.is_none() {
                    Color32::LIGHT_BLUE.gamma_multiply(0.6)
                } else {
                    Color32::WHITE.gamma_multiply(0.6)
                };
                let symbol = if node_info.gateway_for.is_empty() {
                    Some(Symbol::TwoCorners("👤".into()))
                } else {
                    Some(Symbol::Circle("👤".into()))
                };

                LabeledSymbol {
                    position,
                    label,
                    symbol,
                    style: LabeledSymbolStyle {
                        label_corner_radius: 10.0,
                        symbol_size,
                        symbol_background,
                        ..Default::default()
                    },
                }
                .draw(ui, projector);
            }
        }
    }

    fn draw_tracks(self: &mut Box<Self>, ui: &mut egui::Ui, projector: &walkers::Projector<'_>) {
        let default_tracks = Default::default();
        let mut drop_unprecise = false;
        for node_info in self.node_filter.seeker_for(self.nodes, self.nodebook) {
            if Some(MemorySelection::Node(node_info.node_id)) == self.memory.selection
                && let Some(last_position) = node_info.position.last()
                && !last_position.precision_bounds.is_empty()
                && last_position.precision_bounds.len() == 2
            {
                let rect = Rect::from_two_pos(
                    projector
                        .project(last_position.precision_bounds[0])
                        .to_pos2(),
                    projector
                        .project(last_position.precision_bounds[1])
                        .to_pos2(),
                );
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::LIGHT_YELLOW.gamma_multiply(0.6));
            }

            if node_info.position.len() < 2 {
                continue;
            }

            let tracks_config = self
                .memory
                .selected_tracks
                .get(&node_info.node_id)
                .unwrap_or(&default_tracks);

            let stroke = match self.memory.display_tracks {
                DisplayTracks::All => {
                    drop_unprecise = true;
                    if let Some(selection) = self.memory.selection
                        && MemorySelection::Node(node_info.node_id) == selection
                    {
                        drop_unprecise = false;
                    }
                    tracks_config.stroke
                }
                DisplayTracks::OnlySelected => {
                    if tracks_config.enabled {
                        tracks_config.stroke
                    } else {
                        continue;
                    }
                }
            };

            let total_segments = node_info.position.len() - 1;

            for i in 0..total_segments {
                if drop_unprecise && node_info.position[i].precision_bits < 30 {
                    continue;
                }

                let p1 = projector
                    .project(lon_lat(
                        node_info.position[i].longitude,
                        node_info.position[i].latitude,
                    ))
                    .to_pos2();
                let p2 = projector
                    .project(lon_lat(
                        node_info.position[i + 1].longitude,
                        node_info.position[i + 1].latitude,
                    ))
                    .to_pos2();

                ui.painter().line_segment([p1, p2], stroke);
            }
        }
    }

    fn draw_zones(
        self: &mut Box<Self>,
        ui: &mut egui::Ui,
        response: &egui::Response,
        projector: &walkers::Projector<'_>,
        _clicked_pos: Option<Pos2>,
    ) {
        if let Some(MemorySelection::NewZone(zone)) = &mut self.memory.selection {
            let center_coordinates = projector.unproject(response.rect.center().to_vec2());
            let meter_scale = projector.scale_pixel_per_meter(center_coordinates);

            let radius = response.rect.height().min(response.rect.width()) / 2.0 - 100.0;
            zone.radius_meters = radius / meter_scale;
            zone.center = center_coordinates;
            let fill_color = Color32::BLACK.gamma_multiply(0.2);
            let center = response.rect.center();
            let stroke = egui::Stroke::new(1.0, Color32::BLACK);
            ui.painter().circle(center, radius, fill_color, stroke);

            let mut button_position = response.rect.center();
            button_position.y -= 30.0;

            if ui
                .put(
                    Rect::from_center_size(button_position, Vec2::new(140., 20.)),
                    Button::new("APPLY"),
                )
                .clicked()
            {
                let ignore_zone = IgnoreZone {
                    name: String::new(),
                    center: center_coordinates,
                    radius_meters: radius / meter_scale,
                };
                self.nodebook.zone_add(ignore_zone);
                self.memory.selection = None;
            }

            button_position.y += 40.0;

            if ui
                .put(
                    Rect::from_center_size(button_position, Vec2::new(140., 20.)),
                    Button::new("Cancel"),
                )
                .clicked()
            {
                self.memory.selection = None;
            }
        }

        for (_, zone) in self.nodebook.zones_list() {
            let position = zone.center;
            let center = projector.project(position).to_pos2();
            let fill_color = Color32::LIGHT_GRAY.gamma_multiply(0.3);
            let radius = zone.radius_meters * projector.scale_pixel_per_meter(position);
            if radius >= 10.0 {
                ui.painter().circle_filled(center, radius, fill_color);
                if radius >= ZONE_RADIUS_THRESHOLD {
                    ui.painter().text(
                        center,
                        Align2::CENTER_CENTER,
                        zone.name.clone(),
                        FontId::proportional(16.0),
                        Color32::WHITE,
                    );
                }
            }
        }
    }
}

const ZONE_RADIUS_THRESHOLD: f32 = 100.0;

impl<'a> walkers::Plugin for MapPointsPlugin<'a> {
    fn run(
        mut self: Box<Self>,
        ui: &mut egui::Ui,
        response: &egui::Response,
        projector: &walkers::Projector<'_>,
        map_memory: &MapMemory,
    ) {
        self.memory.bounding_box = Some([
            projector.unproject(response.rect.max.to_vec2()),
            projector.unproject(response.rect.min.to_vec2()),
        ]);
        let clicked_pos = response.clicked().then(|| response.hover_pos()).flatten();
        if clicked_pos.is_some() {
            self.memory.selection = None;
        } else {
            ui.input(|reader| {
                if reader.key_pressed(egui::Key::Escape) {
                    self.memory.selection = None;
                }
            });
        }

        let selection = self.memory.selection.and_then(|selection| {
            if let MemorySelection::Node(selected_node_id) = selection {
                self.nodes.get(&selected_node_id)
            } else {
                None
            }
        });

        self.draw_tracks(ui, projector);

        self.draw_zones(ui, response, projector, clicked_pos);

        if let Some(selection) = selection {
            self.draw_selected(ui, response, projector, selection, clicked_pos);
        } else {
            self.draw_regular(ui, map_memory.zoom(), projector, clicked_pos);
        }
    }
}
