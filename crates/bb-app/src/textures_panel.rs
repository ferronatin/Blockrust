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
    use crate::theme as t;
    if app.project.textures.is_empty() {
        return;
    }
    let dir = app.project_dir();
    let has_selection = !app.selected_elements().is_empty();
    let mut apply = None;
    let mut remove = None;
    let textures = app.project.textures.clone();
    for texture in &textures {
        let thumb = app.thumbnails.get(ui.ctx(), texture, dir.as_deref());
        let active = crate::uv_panel::active_texture(app).is_some_and(|x| x.uuid == texture.uuid);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 56.0), egui::Sense::click());
        let painter = ui.painter_at(rect);
        if active {
            painter.rect_filled(rect, 0.0, t::SELECTED);
        } else if response.hovered() {
            painter.rect_filled(rect, 0.0, t::ELEVATED);
        }
        let img =
            egui::Rect::from_min_size(rect.min + egui::vec2(8.0, 4.0), egui::vec2(48.0, 48.0));
        painter.rect_filled(img, 0.0, t::CHECKERBOARD);
        if let Some((handle, _)) = &thumb {
            egui::Image::new(handle).paint_at(ui, img);
        }
        painter.text(
            egui::pos2(img.right() + 10.0, rect.top() + 18.0),
            egui::Align2::LEFT_CENTER,
            &texture.name,
            egui::FontId::proportional(15.5),
            if active { t::LIGHT } else { t::TEXT },
        );
        let size = match &thumb {
            Some((_, [w, h])) => format!("{w} × {h} px"),
            None => "imagem não encontrada".into(),
        };
        painter.text(
            egui::pos2(img.right() + 10.0, rect.top() + 38.0),
            egui::Align2::LEFT_CENTER,
            size,
            egui::FontId::proportional(13.5),
            t::SUBTLE,
        );
        if response.clicked() {
            app.active_texture = Some(texture.uuid);
        }
        if response.double_clicked() && has_selection {
            apply = Some(texture.uuid);
        }
        response.context_menu(|ui| {
            if ui
                .add_enabled(
                    has_selection,
                    egui::Button::new("Aplicar aos elementos selecionados"),
                )
                .clicked()
            {
                apply = Some(texture.uuid);
                ui.close();
            }
            if ui.button("Apagar").clicked() {
                remove = Some(texture.uuid);
                ui.close();
            }
        });
    }
    if let Some(x) = apply {
        app.apply_texture_to_selection(x);
    }
    if let Some(x) = remove {
        app.remove_texture(x);
    }
}
