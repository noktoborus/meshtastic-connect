//! UI for editing the client keyring.

use crate::app::{
    ChannelPublicy, ChannelStats,
    telemetry_formatter::{BarometricUnit, TelemetryFormatter, TemperatureUnit},
};
use egui::RichText;
use meshtastic_connect::keyring::{Keyring, key::Key, node_id::NodeId};
use std::{collections::HashMap, sync::LazyLock};

#[derive(Default, serde::Deserialize, serde::Serialize)]
/// The state of the keyring editor.
pub struct Settings {
    /// The YAML text being edited.
    pub keyring_edit: String,
    /// The last error when saving the edited keyring.
    pub encoder_error: Option<String>,
}

const SPACE_SIZE: f32 = 13.0;

impl Settings {
    /// Create an editor from the current keyring.
    pub fn new(keyring: &Keyring) -> Self {
        Self {
            encoder_error: None,
            keyring_edit: serde_yaml_ng::to_string(keyring).unwrap(),
        }
    }

    /// Draw the editor and apply any confirmed changes.
    pub fn ui(
        &mut self,
        root_ui: &mut egui::Ui,
        keyring: &mut Keyring,
        telemetry_formatter: &mut TelemetryFormatter,
        channel_stats: &HashMap<ChannelPublicy, ChannelStats>,
    ) -> bool {
        let mut need_update = false;

        egui::CentralPanel::default().show(root_ui, |ui| {
            #[cfg(target_arch = "wasm32")]
            ui.label("Настройки хранятся локально в хранилище браузера");
            #[cfg(target_os = "windows")]
            ui.label("Настройки хранятся локально в %APPDATA%\\Softnode");
            #[cfg(target_os = "linux")]
            ui.label("Настройки хранятся локально в $HOME/.local/share/Softnode");
            ui.label("При обновлении версии приложения, настройки могут быть сброшены на значения по умолчанию");
            ui.add_space(SPACE_SIZE);

            let text = telemetry_formatter.temperature_units.to_string();
            egui::ComboBox::from_label("Temperature Units").selected_text(text).show_ui(ui, |ui| {
                ui.selectable_value(&mut telemetry_formatter.temperature_units,
                    TemperatureUnit::Celsius, TemperatureUnit::Celsius.to_string());
                ui.selectable_value(&mut telemetry_formatter.temperature_units,
                    TemperatureUnit::Fahrenheit, TemperatureUnit::Fahrenheit.to_string());

            });

            let text = telemetry_formatter.barometric_units.to_string();
            egui::ComboBox::from_label("Barometric Units").selected_text(text).show_ui(ui, |ui|  {
                ui.selectable_value(&mut telemetry_formatter.barometric_units,
                    BarometricUnit::Hectopascals,
                    BarometricUnit::Hectopascals.to_string());
                ui.selectable_value(&mut telemetry_formatter.barometric_units,
                    BarometricUnit::MillimetersOfMercury,
                    BarometricUnit::MillimetersOfMercury.to_string());

            });

            ui.add_space(SPACE_SIZE);

            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Theme");
                egui::widgets::global_theme_preference_buttons(ui);

                let theme =
                    egui_extras::syntax_highlighting::CodeTheme::from_memory(ui.ctx(), ui.style());

                ui.add_space(SPACE_SIZE);
                ui.heading("Ключи");

                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                    let mut layout_job = egui_extras::syntax_highlighting::highlight(
                        ui.ctx(),
                        ui.style(),
                        &theme,
                        buf.as_str(),
                        "yaml",
                    );
                    layout_job.wrap.max_width = wrap_width;
                    ui.fonts_mut(|f| f.layout_job(layout_job))
                };
                ui.collapsing("Информация о ключах", |ui| {
                    #[cfg(target_arch = "wasm32")]
                    ui.label("Ключи не передаются на сервер, а хранятся в браузере в локальном хранилище в открытом виде.");

                    ui.label("При применении ключей, все сообщения будут обновлены");

                    static KEYRING_YAML: LazyLock<String> = LazyLock::new(|| {
                        let mut example_keyring = Keyring::new();
                        example_keyring.add_channel_with_name("SecretChannel", Key::K256(Default::default()));
                        example_keyring.add_channel_with_name("AES-128_Channel", Key::K128(Default::default()));
                        example_keyring.add_channel(0x10.into(), Key::K128(Default::default()));
                        example_keyring.add_peer(NodeId::from(0xb00bb00b), Default::default());
                        example_keyring.add_remote_peer(NodeId::from(0xdeadbeef), Default::default());
                        match serde_yaml_ng::to_string(&example_keyring) {
                            Ok(yaml) => yaml,
                            Err(err) => format!("serialize error: {err}"),
                        }
                    });

                    ui.label("Пример конфигурации:");
                    let theme = egui_extras::syntax_highlighting::CodeTheme::from_memory(ui.ctx(), ui.style());
                    egui_extras::syntax_highlighting::code_view_ui(ui, &theme, KEYRING_YAML.as_str(), "yaml");
                });
                if !channel_stats.is_empty() {
                    ui.collapsing(format!("Channel Stats ({} channels)", channel_stats.len()), |ui| {
                        let mut display_chan_info = |k: &ChannelPublicy, v: &ChannelStats| {
                            match k {
                                ChannelPublicy::Famous(channel) =>{
                                    ui.horizontal(|ui| {
                                        let name = channel.name.as_ref().map(|v| RichText::new(v).strong()).unwrap_or_else(|| RichText::new("<name not set>").italics());
                                        ui.label(RichText::new("-").strong());
                                        ui.label(name);
                                        ui.label(channel.channel_hash.to_string());
                                    });
                                },

                                ChannelPublicy::Underground(channel_hash) => {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("-").strong());
                                        ui.label(RichText::new(channel_hash.to_string()).strong());
                                    });
                                }
                            };
                            ui.vertical(|ui| {
                                ui.label(format!("messages: {} (encrypted: {}, decrypted: {}, pki: {})", v.messages, v.encrypted, v.decrypted, v.pki_messages));
                                ui.label(format!("participants: {}", v.participants.len()));
                            });
                        };

                        for (k, v) in channel_stats.iter().filter(|(k, _)| matches!(k, ChannelPublicy::Famous(_))) {
                            display_chan_info(k, v);
                        }

                        for (k, v) in channel_stats.iter().filter(|(k, _)| matches!(k, ChannelPublicy::Underground(_))) {
                            display_chan_info(k, v);
                        }
                    });
                }
                ui.add(
                    egui::TextEdit::multiline(&mut self.keyring_edit)
                        .font(egui::TextStyle::Monospace)
                        .code_editor()
                        .desired_rows(12)
                        .lock_focus(true)
                        .desired_width(f32::INFINITY)
                        .layouter(&mut layouter),
                )
                .accessible_name("Keyring YAML");

                if let Some(error_text) = &self.encoder_error {
                    ui.label(error_text);
                }

                if ui.button("Применить ключи").clicked() {
                    match serde_yaml_ng::from_str::<Keyring>(&self.keyring_edit) {
                        Ok(new_keyring) => {
                            log::info!("New keyring: {:?}", new_keyring);
                            *keyring = new_keyring;
                            self.encoder_error = None;
                            need_update = true;
                        }
                        Err(error) => {
                            log::error!("keyring parsing error: {error}");
                            self.encoder_error = Some(error.to_string());
                        }
                    }
                }

                ui.add_space(SPACE_SIZE);
            });
        });

        need_update
    }
}
