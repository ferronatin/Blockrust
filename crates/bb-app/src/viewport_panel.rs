//! The 3D viewport: renders the scene with bb-render into a texture, shows it
//! as an image and handles camera navigation, picking and the move gizmo.

use bb_render::{SceneMesh, SceneOptions, Viewport};
use eframe::egui::{self, Color32, Rect, Sense, pos2};
use glam::Vec2;

use crate::app::BlockrustApp;

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui, frame: &eframe::Frame) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let Some(rs) = frame.wgpu_render_state() else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "wgpu is not available",
            egui::FontId::proportional(16.0),
            Color32::LIGHT_RED,
        );
        return;
    };

    // --- gizmo first: it may claim the pointer ---
    let gizmo_owns_pointer = crate::gizmo::interact(app, ui, rect, &response);

    // --- navigation (Blockbench: left drag rotates, right/middle drag pans) ---
    if !gizmo_owns_pointer {
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            app.camera.orbit(Vec2::new(delta.x, delta.y));
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged_by(egui::PointerButton::Primary)
                && ui.input(|i| i.modifiers.shift))
        {
            app.camera.pan(Vec2::new(delta.x, delta.y), rect.height());
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.camera.zoom(scroll / 50.0);
        }
    }

    // --- picking ---
    if response.clicked()
        && !gizmo_owns_pointer
        && let Some(pos) = response.interact_pointer_pos()
    {
        let ndc = Vec2::new(
            (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0,
            1.0 - (pos.y - rect.min.y) / rect.height() * 2.0,
        );
        let (origin, dir) = app.camera.ray(ndc, rect.width() / rect.height().max(1.0));
        let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        match bb_render::pick::pick_cube(&app.project, origin, dir) {
            Some((id, _)) => app.select(id, additive),
            None if !additive => app.clear_selection(),
            None => {}
        }
    }

    // --- render ---
    let device = &rs.device;
    let queue = &rs.queue;
    let needs_scene = app.rendered_revision != Some(app.revision)
        || app.synced_textures_revision != Some(app.textures_revision);
    let options = needs_scene.then(|| SceneOptions {
        selected: app.selected_elements(),
        show_grid: app.show_grid,
        solid: app.solid_view,
    });
    let viewport = app
        .viewport
        .get_or_insert_with(|| Viewport::new(device, queue));
    if app.synced_textures_revision != Some(app.textures_revision) {
        let dir = app
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));
        viewport.sync_textures(device, queue, &app.project, dir.as_deref());
        app.synced_textures_revision = Some(app.textures_revision);
        app.rendered_revision = None;
    }
    if let Some(options) = options {
        let scene = SceneMesh::build(&app.project, &options, &|u| viewport.image_size(u));
        viewport.upload_scene(device, queue, &scene);
        app.rendered_revision = Some(app.revision);
    }
    let ppp = ui.ctx().pixels_per_point();
    let size = [
        (rect.width() * ppp).round() as u32,
        (rect.height() * ppp).round() as u32,
    ];
    viewport.render(device, queue, size, &app.camera);

    let Some(view) = viewport.output_view() else {
        return;
    };
    let generation = viewport.generation();
    let texture_id = {
        let mut renderer = rs.renderer.write();
        match app.viewport_texture {
            Some((id, current)) if current == generation => id,
            Some((id, _)) => {
                renderer.update_egui_texture_from_wgpu_texture(device, view, wgpu_filter(), id);
                app.viewport_texture = Some((id, generation));
                id
            }
            None => {
                let id = renderer.register_native_texture(device, view, wgpu_filter());
                app.viewport_texture = Some((id, generation));
                id
            }
        }
    };
    ui.painter().image(
        texture_id,
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    crate::gizmo::paint(app, ui, rect);

    if app.project.elements.is_empty() {
        ui.painter().text(
            rect.center_bottom() - egui::vec2(0.0, 24.0),
            egui::Align2::CENTER_BOTTOM,
            "Ctrl+N adds a cube · drop a .bbmodel or .png here",
            egui::FontId::proportional(14.0),
            Color32::from_gray(140),
        );
    }
}

fn wgpu_filter() -> eframe::wgpu::FilterMode {
    eframe::wgpu::FilterMode::Linear
}
