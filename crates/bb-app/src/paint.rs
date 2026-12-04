//! Texture painting (filled in by phase 3).

use bb_core::{Texture, Uuid};
use eframe::egui;

use crate::app::BlockrustApp;
use crate::uv_panel::UvTransform;

pub fn toolbar(_app: &mut BlockrustApp, _ui: &mut egui::Ui) {}

pub fn canvas_texture(
    _app: &mut BlockrustApp,
    _ctx: &egui::Context,
    _texture: &Texture,
) -> Option<egui::TextureId> {
    None
}

pub fn uv_canvas_interact(
    _app: &mut BlockrustApp,
    _ui: &egui::Ui,
    _response: &egui::Response,
    _tf: UvTransform,
    _texture: Uuid,
) {
}
