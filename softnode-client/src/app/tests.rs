use egui_kittest::{Harness, kittest::Queryable as _};

use super::{Panel, SoftNodeApp};

fn app() -> Harness<'static, SoftNodeApp> {
    Harness::builder()
        .with_size(egui::vec2(900.0, 700.0))
        .build_eframe(|cc| SoftNodeApp::new(cc))
}

#[test]
fn opens_telemetry_through_the_view_menu() {
    let mut harness = app();
    harness.get_by_label("Journal").click_accesskit();
    harness.run();
    harness.get_by_label("Telemetry").click_accesskit();
    harness.run();

    assert!(matches!(
        harness.state().persistent.active_panel,
        Panel::Telemetry(_)
    ));
}

#[test]
fn opens_settings_and_names_the_key_editor() {
    let mut harness = app();
    harness.get_by_label("Settings").click_accesskit();
    harness.run();

    assert!(matches!(
        harness.state().persistent.active_panel,
        Panel::Settings(_)
    ));
    harness.get_by_label("Keyring YAML");
}

#[test]
fn opens_the_node_list_and_names_its_filter() {
    let mut harness = app();
    harness.get_by_label("Nodes").click_accesskit();
    harness.run();

    assert!(harness.state().persistent.roster.show);
    harness.get_by_label("Filter nodes");
}
