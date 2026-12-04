//! Blockrust desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim_panel;
mod app;
mod controller_panel;
mod gizmo;
mod outliner_panel;
mod paint;
mod properties_panel;
mod textures_panel;
mod uv_panel;
mod viewport_panel;

fn main() -> eframe::Result {
    let file = std::env::args().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Blockrust")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([640.0, 400.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        "Blockrust",
        options,
        Box::new(move |cc| Ok(Box::new(app::BlockrustApp::new(cc, file)))),
    )
}
