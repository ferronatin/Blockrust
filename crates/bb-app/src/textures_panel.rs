//! The textures panel: thumbnails, import, apply to selection, delete.

use std::collections::HashMap;

use bb_core::Uuid;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

use crate::app::BlockrustApp;

type Thumbnail = (TextureHandle, [u32; 2]);

/// Thumbnails for the panel, decoded once per texture change.
#[derive(Default)]
pub struct Thumbnails {
    cache: HashMap<Uuid, (u64, Option<Thumbnail>)>,
}

impl Thumbnails {
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        app_texture: &bb_core::Texture,
        dir: Option<&std::path::Path>,
    ) -> Option<Thumbnail> {
        let fp = bb_render::textures::fingerprint(app_texture);
        if let Some((cached_fp, handle)) = self.cache.get(&app_texture.uuid)
            && *cached_fp == fp
        {
            return handle.clone();
        }
        let handle = bb_render::textures::load_texture_image(app_texture, dir).map(|img| {
            let size = [img.width() as usize, img.height() as usize];
            let color = ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            let tex = ctx.load_texture(
                format!("thumb-{}", app_texture.uuid),
                color,
                TextureOptions::NEAREST,
            );
            (tex, [img.width(), img.height()])
        });
        self.cache.insert(app_texture.uuid, (fp, handle.clone()));
        handle
    }
}

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Textures");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("Import…").clicked() {
                app.import_texture_dialog();
            }
            if ui
                .small_button("+ New")
                .on_hover_text("Create a blank texture")
                .clicked()
            {
                app.new_texture();
            }
        });
    });
    ui.separator();
    if app.project.textures.is_empty() {
        ui.weak("No textures. Import a PNG or drop it on the window.");
        return;
    }

    let dir = app.project_dir();
    let has_selection = !app.selected_elements().is_empty();
    let mut apply = None;
    let mut remove = None;
    let textures = app.project.textures.clone();
    for texture in &textures {
        ui.horizontal(|ui| {
            let thumb = app.thumbnails.get(ui.ctx(), texture, dir.as_deref());
            let active =
                crate::uv_panel::active_texture(app).is_some_and(|t| t.uuid == texture.uuid);
            let response = match &thumb {
                Some((handle, _)) => ui.add(
                    egui::Image::new(handle)
                        .fit_to_exact_size(egui::vec2(40.0, 40.0))
                        .sense(egui::Sense::click()),
                ),
                None => ui.add_sized([40.0, 40.0], egui::Button::new("?")),
            };
            if active {
                ui.painter().rect_stroke(
                    response.rect.expand(2.0),
                    2.0,
                    egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Outside,
                );
            }
            if response.on_hover_text("Show in the texture view").clicked() {
                app.active_texture = Some(texture.uuid);
            }
            ui.vertical(|ui| {
                ui.label(&texture.name);
                if let Some((_, [w, h])) = thumb {
                    ui.weak(format!("{w} × {h} px"));
                } else {
                    ui.weak("image not found");
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(has_selection, egui::Button::new("Apply").small())
                        .on_hover_text("Use on every face of the selected cubes")
                        .clicked()
                    {
                        apply = Some(texture.uuid);
                    }
                    if ui.small_button("Delete").clicked() {
                        remove = Some(texture.uuid);
                    }
                });
            });
        });
        ui.add_space(4.0);
    }
    if let Some(t) = apply {
        app.apply_texture_to_selection(t);
    }
    if let Some(t) = remove {
        app.remove_texture(t);
    }
}
