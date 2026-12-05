//! Main views of the client.

use super::*;

impl SoftNodeApp {
    pub(super) fn update_central_panel(&mut self, root_ui: &mut egui::Ui) {
        let ctx = root_ui.ctx().clone();
        if matches!(self.persistent.active_panel, Panel::Settings(_)) {
            egui::Panel::top("Connection settings").show(root_ui, |ui| {
                ui.heading("Connection");
                self.connection_ui(ui);
            });
        }
        match &mut self.persistent.active_panel {
            Panel::Journal => {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    self.persistent
                        .journal
                        .ui(ui, &self.journal, &mut self.persistent.node_filter)
                });
            }
            Panel::Telemetry(telemetry) => {
                let fill_color = root_ui.style().visuals.extreme_bg_color;
                let frame = egui::Frame::default().fill(fill_color).inner_margin(0);
                egui::CentralPanel::default()
                    .frame(frame)
                    .show(root_ui, |ui| {
                        let mut start_datetime = DateTime::<Utc>::MAX_UTC;
                        let mut telemetry_list = Vec::new();

                        for (telemetry_variant, enabled_for) in
                            self.persistent.roster.telemetry_enabled_for.iter()
                        {
                            for node_id in enabled_for {
                                if let Some(node_info) = self.nodes.get(node_id)
                                    && let Some(telemetry_store) =
                                        node_info.telemetry.get(telemetry_variant)
                                    && let Some(first) = telemetry_store.values.first()
                                {
                                    start_datetime = first.timestamp.min(start_datetime);
                                    let title = if let Some(extended) =
                                        node_info.extended_info_history.last()
                                    {
                                        format!(
                                            "{}: {} {}",
                                            telemetry_variant, node_id, extended.short_name
                                        )
                                    } else {
                                        format!("{}: {}", telemetry_variant, node_id)
                                    };
                                    telemetry_list.push((
                                        title,
                                        *telemetry_variant,
                                        telemetry_store,
                                    ));
                                }
                            }
                        }

                        if !telemetry_list.is_empty() {
                            telemetry.ui(
                                ui,
                                start_datetime,
                                telemetry_list,
                                &self.persistent.telemetry_formatter,
                            )
                        } else {
                            self.persistent.roster.show = true;
                            ui.label("Select a telemetry on left panel to display");
                        }
                    });
            }
            Panel::Settings(settings) => {
                if settings.ui(
                    root_ui,
                    &mut self.keyring,
                    &mut self.persistent.telemetry_formatter,
                    &self.channel_stats,
                ) {
                    self.last_sync_point = None;
                    self.link = None;
                    self.status = "Reconnect to reload the journal".into();
                    self.nodes.clear();
                    self.journal.clear();
                    self.persistent.active_panel = Panel::Journal;
                    ctx.request_repaint();
                }
            }
            Panel::Rssi(node_id, telemetry) => {
                let mut start_datetime = DateTime::<Utc>::MAX_UTC;

                if let Some(node_info) = &self.nodes.get(node_id) {
                    let mut max_rssi = f32::MIN;
                    let mut rssi_per_gw: HashMap<Option<NodeId>, Vec<TelemetryValue>> =
                        Default::default();

                    for packet_info in &node_info.packet_statistics {
                        start_datetime = packet_info.timestamp.min(start_datetime);
                        if let Some(rx_info) = &packet_info.rx_info {
                            max_rssi = max_rssi.max(rx_info.rx_rssi as f32);
                            let rssi_telemetry = TelemetryValue {
                                timestamp: packet_info.timestamp,
                                value: rx_info.rx_rssi as f64,
                            };

                            rssi_per_gw
                                .entry(packet_info.gateway)
                                .or_default()
                                .push(rssi_telemetry);
                        }
                    }

                    let mut rssi_per_gw_sorted: Vec<_> = rssi_per_gw.iter().collect();
                    rssi_per_gw_sorted.sort_by_key(|(k, _)| **k);

                    egui::CentralPanel::default().show(root_ui, |ui| {
                        let title =
                            if let Some(extended_info) = node_info.extended_info_history.last() {
                                format!(
                                    "{} {}\nRSSI per gateways",
                                    node_id, extended_info.short_name
                                )
                            } else {
                                format!("{}\nRSSI per gateways", node_id)
                            };
                        if !rssi_per_gw_sorted.is_empty() {
                            telemetry.ui(
                                ui,
                                &self.nodes,
                                start_datetime,
                                rssi_per_gw_sorted,
                                None,
                                Some(title),
                                false,
                                Some(max_rssi),
                            )
                        } else {
                            ui.label("No data");
                        }
                    });
                }
            }
            Panel::Hops(node_id, telemetry) => {
                let mut start_datetime = DateTime::<Utc>::MAX_UTC;

                if let Some(node_info) = &self.nodes.get(node_id) {
                    let mut hops_per_gw: HashMap<Option<NodeId>, Vec<TelemetryValue>> =
                        Default::default();
                    let mut dup_packets: HashMap<(Option<NodeId>, u32), Vec<TelemetryValue>> =
                        Default::default();

                    for packet_info in &node_info.packet_statistics {
                        start_datetime = packet_info.timestamp.min(start_datetime);
                        let distance = packet_info
                            .hop_distance
                            .map(|v| v as f64)
                            .unwrap_or(-(packet_info.hop_limit as f64));

                        let hop_telemetry = TelemetryValue {
                            timestamp: packet_info.timestamp,
                            value: distance,
                        };

                        dup_packets
                            .entry((packet_info.gateway, packet_info.packet_id))
                            .or_default()
                            .push(hop_telemetry.clone());

                        hops_per_gw
                            .entry(packet_info.gateway)
                            .or_default()
                            .push(hop_telemetry);
                    }

                    let mut hops_per_gw_sorted: Vec<_> = hops_per_gw.iter().collect();
                    hops_per_gw_sorted.sort_by_key(|(k, _)| **k);

                    egui::CentralPanel::default().show(root_ui, |ui| {
                        let title =
                            if let Some(extended_info) = node_info.extended_info_history.last() {
                                format!(
                                    "{} {}\nHops away/hop limit per gateways",
                                    node_id, extended_info.short_name
                                )
                            } else {
                                format!("{}\nHops away/hop limit per gateways", node_id)
                            };
                        if !hops_per_gw_sorted.is_empty() {
                            telemetry.ui(
                                ui,
                                &self.nodes,
                                start_datetime,
                                hops_per_gw_sorted,
                                Some(dup_packets),
                                Some(title),
                                false,
                                None,
                            )
                        } else {
                            ui.label("No data");
                        }
                    });
                }
            }
            Panel::GatewayByRSSI(gateway_id, telemetry) => {
                if let Some(gateway_info) = self.nodes.get(gateway_id) {
                    let mut rssi_per_node: HashMap<Option<NodeId>, Vec<TelemetryValue>> =
                        Default::default();
                    let mut start_datetime = DateTime::<Utc>::MAX_UTC;
                    let mut max_rssi = f32::MIN;

                    for (node_id, gateway_infos) in &gateway_info.gateway_for {
                        for gateway_info in gateway_infos {
                            start_datetime = gateway_info.timestamp.min(start_datetime);
                            let telemetry_value = TelemetryValue {
                                timestamp: gateway_info.timestamp,
                                value: gateway_info
                                    .rx_info
                                    .as_ref()
                                    .map(|rx_info| {
                                        max_rssi = max_rssi.max(rx_info.rx_rssi as f32);
                                        rx_info.rx_rssi as f64
                                    })
                                    .unwrap_or(0.0),
                            };
                            rssi_per_node
                                .entry(Some(*node_id))
                                .or_default()
                                .push(telemetry_value);
                        }
                    }

                    let mut sorted: Vec<_> = rssi_per_node.iter().collect();
                    sorted.sort_by_key(|(k, _)| *k);

                    egui::CentralPanel::default().show(root_ui, |ui| {
                        if !sorted.is_empty() {
                            telemetry.ui(
                                ui,
                                &self.nodes,
                                start_datetime,
                                sorted,
                                None,
                                Some(format!("{} RSSI", gateway_id)),
                                false,
                                Some(max_rssi),
                            )
                        } else {
                            ui.label("No data");
                        }
                    });
                }
            }
            Panel::Map => {
                let frame = egui::Frame::default().inner_margin(0);
                egui::CentralPanel::default()
                    .frame(frame)
                    .show(root_ui, |ui| {
                        self.persistent.map.ui(
                            ui,
                            &mut self.map_context,
                            &mut self.persistent.node_filter,
                            &self.nodes,
                            &mut self.nodebook,
                        )
                    });
            }
            Panel::GatewayByHops(gateway_id, telemetry) => {
                if let Some(gateway_info) = self.nodes.get(gateway_id) {
                    let mut start_datetime = DateTime::<Utc>::MAX_UTC;
                    let mut hops_per_node: HashMap<Option<NodeId>, Vec<TelemetryValue>> =
                        Default::default();
                    let mut dup_packets: HashMap<(Option<NodeId>, u32), Vec<TelemetryValue>> =
                        Default::default();

                    for (node_id, gateway_infos) in &gateway_info.gateway_for {
                        for gateway_info in gateway_infos {
                            start_datetime = gateway_info.timestamp.min(start_datetime);
                            let telemetry_value = TelemetryValue {
                                timestamp: gateway_info.timestamp,
                                value: if let Some(hop_distance) = gateway_info.hop_distance {
                                    hop_distance as f64
                                } else {
                                    -(gateway_info.hop_limit as f64)
                                },
                            };

                            dup_packets
                                .entry((Some(*node_id), gateway_info.packet_id))
                                .or_default()
                                .push(telemetry_value.clone());

                            hops_per_node
                                .entry(Some(*node_id))
                                .or_default()
                                .push(telemetry_value);
                        }
                    }

                    let mut sorted: Vec<_> = hops_per_node.iter().collect();
                    sorted.sort_by_key(|(k, _)| *k);

                    egui::CentralPanel::default().show(root_ui, |ui| {
                        if !sorted.is_empty() {
                            telemetry.ui(
                                ui,
                                &self.nodes,
                                start_datetime,
                                sorted,
                                Some(dup_packets),
                                Some(format!("{} hops", gateway_id)),
                                false,
                                None,
                            )
                        } else {
                            ui.label("No data");
                        }
                    });
                }
            }
            Panel::NodeDump => {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    self.persistent.node_dump.ui(
                        ui,
                        self.persistent
                            .node_filter
                            .seeker_for(&self.nodes, &self.nodebook),
                        &self.nodebook,
                    )
                });
            }
        };
    }
}
