//! Blockrust desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod actions;
mod ai_panel;
mod anim_panel;
mod app;
mod controller_panel;
mod gizmo;
mod outliner_panel;
mod paint;
mod panels;
mod plugins;
mod properties_panel;
mod shell;
mod start_screen;
mod textures_panel;
mod theme;
mod ui_data;
mod updater;
mod uv_panel;
mod viewport_panel;

fn main() -> eframe::Result {
    let file = std::env::args().nth(1).map(std::path::PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Blockrust")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            // Blockbench draws its own title bar with the menus and window buttons.
            .with_decorations(false)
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
