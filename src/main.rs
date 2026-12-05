#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod arranger;
mod assistant;
mod browser;
mod channel_strip;
mod core_library;
mod demo;
mod drum_samples;
mod effects;
mod engine;
mod input;
mod matrix;
mod midi_editor;
mod midi_file;
#[cfg(windows)]
mod native_menu;
mod plugin_catalog;
mod plugin_transport;
mod project;
mod stock_reverb;
mod view;

fn main() -> eframe::Result {
    if plugin_catalog::handle_probe() {
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1390.0, 890.0])
            .with_min_inner_size([940.0, 650.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Nouregen",
        options,
        Box::new(|context| {
            app::theme(&context.egui_ctx);
            let mut app = app::Workstation::new();
            app.attach_window(context);
            Ok(Box::new(app))
        }),
    )
}
