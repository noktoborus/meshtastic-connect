//! The Softnode client application.
#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use softnode_client::app::SoftNodeApp;

mod render;

fn main() -> eframe::Result {
    use env_logger::Env;

    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();

    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([400.0, 300.0])
        .with_min_inner_size([300.0, 220.0]);
    eframe::run_native(
        "Softnode",
        render::native_options(viewport),
        Box::new(|cc| {
            walkers::install_renderer(cc.wgpu_render_state.as_ref());
            if let Some(state) = &cc.wgpu_render_state {
                render::log_adapter(state);
            }
            Ok(Box::new(SoftNodeApp::new(cc)))
        }),
    )
}
