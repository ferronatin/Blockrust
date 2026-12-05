//! Paint mode: brush, eraser, fill and color picker on the 3D model and in
//! the 2D texture view, with layers.
//!
//! Each texture being painted has a [`Canvas`] (its layers) cached here.
//! Strokes change the canvas and update the viewport and 2D view live; when
//! the stroke ends the canvas is written back into the project texture as one
//! undo step.

use std::collections::HashMap;

use bb_core::{Texture, Uuid};
use bb_history::Aspects;
use bb_texture::{BrushSettings, Canvas};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};

use crate::app::BlockrustApp;
use crate::uv_panel::UvTransform;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaintTool {
    #[default]
    Brush,
    Eraser,
    Fill,
    Picker,
    Select,
}

impl PaintTool {
    pub const ALL: [PaintTool; 5] = [
        PaintTool::Brush,
        PaintTool::Eraser,
        PaintTool::Fill,
        PaintTool::Picker,
        PaintTool::Select,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaintTool::Brush => "Brush",
            PaintTool::Eraser => "Eraser",
            PaintTool::Fill => "Fill",
            PaintTool::Picker => "Picker",
            PaintTool::Select => "Select",
        }
    }

    pub fn key_hint(self) -> &'static str {
        match self {
            PaintTool::Brush => "B",
            PaintTool::Eraser => "E",
            PaintTool::Fill => "G",
            PaintTool::Picker => "I",
            PaintTool::Select => "M",
        }
    }
}

struct CanvasEntry {
    canvas: Canvas,
    /// Fingerprint of the project texture the canvas was loaded from.
    fingerprint: u64,
    handle: Option<TextureHandle>,
    /// Pixels changed since the last upload to egui / the viewport.
    egui_dirty: bool,
}

struct Stroke {
    texture: Uuid,
    last: (i64, i64),
}

pub struct PaintState {
    pub tool: PaintTool,
    pub color: Color32,
    pub size: u32,
    /// 0..=1
    pub opacity: f32,
    /// Fill tolerance per channel (0..=255).
    pub tolerance: u8,
    pub shape: bb_texture::BrushShape,
    /// 0..=1, round brushes only.
    pub softness: f32,
    /// Rectangle selection `[x0, y0, x1, y1)` on a texture; tools stay inside it.
    pub selection: Option<(Uuid, bb_texture::ClipRect)>,
    select_start: Option<(Uuid, (i64, i64))>,
    canvases: HashMap<Uuid, CanvasEntry>,
    /// Selected layer per texture (index into the canvas layers).
    pub active_layer: HashMap<Uuid, usize>,
    stroke: Option<Stroke>,
    /// Textures whose pixels must be re-uploaded to the viewport.
    pub gpu_dirty: Vec<Uuid>,
}

impl Default for PaintState {
    fn default() -> Self {
        PaintState {
            tool: PaintTool::Brush,
            color: Color32::from_rgb(0xe0, 0x3c, 0x3c),
            size: 1,
            opacity: 1.0,
            tolerance: 0,
            shape: bb_texture::BrushShape::Square,
            softness: 0.0,
            selection: None,
            select_start: None,
            canvases: HashMap::new(),
            active_layer: HashMap::new(),
            stroke: None,
            gpu_dirty: Vec::new(),
        }
    }
}

impl PaintState {
    /// Forgets cached canvases (new project), keeping the tool settings.
    pub fn reset_canvases(&mut self) {
        self.canvases.clear();
        self.active_layer.clear();
        self.stroke = None;
        self.gpu_dirty.clear();
    }

    pub fn is_painting(&self) -> bool {
        self.stroke.is_some()
    }

    fn brush(&self, texture: Uuid) -> BrushSettings {
        BrushSettings {
            color: self.color.to_srgba_unmultiplied(),
            size: self.size,
            opacity: self.opacity,
            eraser: self.tool == PaintTool::Eraser,
            shape: self.shape,
            softness: self.softness,
            clip: self.clip_for(texture),
        }
    }

    /// The selection rectangle, if it belongs to `texture`.
    pub fn clip_for(&self, texture: Uuid) -> Option<bb_texture::ClipRect> {
        self.selection
            .filter(|(t, _)| *t == texture)
            .map(|(_, r)| r)
    }

    pub fn layer_of(&self, texture: Uuid) -> usize {
        self.active_layer
            .get(&texture)
            .copied()
            .unwrap_or(usize::MAX)
    }

    /// Flattened pixels of a canvas, for uploading to the viewport.
    pub fn composite(&self, texture: Uuid) -> Option<image::RgbaImage> {
        self.canvases.get(&texture).map(|e| e.canvas.composite())
    }

    pub fn canvas(&self, texture: Uuid) -> Option<&Canvas> {
        self.canvases.get(&texture).map(|e| &e.canvas)
    }
}

/// Loads (or reloads after undo, import...) the canvas for a texture.
fn ensure_canvas(app: &mut BlockrustApp, texture: Uuid) -> bool {
    let Some(t) = app.project.texture(texture) else {
        return false;
    };
    let fp = bb_render::textures::fingerprint(t);
    let painting_this = app
        .paint
        .stroke
        .as_ref()
        .is_some_and(|s| s.texture == texture);
    if let Some(e) = app.paint.canvases.get(&texture)
        && (e.fingerprint == fp || painting_this)
    {
        return true;
    }
    let dir = app.project_dir();
    let flat = bb_render::textures::load_texture_image(t, dir.as_deref());
    let canvas = Canvas::from_texture(t, flat);
    let layers = canvas.layers.len();
    let handle = app.paint.canvases.remove(&texture).and_then(|e| e.handle);
    app.paint.canvases.insert(
        texture,
        CanvasEntry {
            canvas,
            fingerprint: fp,
            handle,
            egui_dirty: true,
        },
    );
    let layer = app.paint.active_layer.entry(texture).or_insert(layers - 1);
    if *layer >= layers {
        *layer = layers - 1;
    }
    true
}

/// egui texture showing the canvas (kept in sync while painting).
pub fn canvas_texture(
    app: &mut BlockrustApp,
    ctx: &egui::Context,
    texture: &Texture,
) -> Option<egui::TextureId> {
    if !ensure_canvas(app, texture.uuid) {
        return None;
    }
    let entry = app.paint.canvases.get_mut(&texture.uuid)?;
    if entry.egui_dirty || entry.handle.is_none() {
        let img = entry.canvas.composite();
        let color = ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        );
        match &mut entry.handle {
            Some(h) => h.set(color, TextureOptions::NEAREST),
            None => {
                entry.handle = Some(ctx.load_texture(
                    format!("paint-{}", texture.uuid),
                    color,
                    TextureOptions::NEAREST,
                ))
            }
        }
        entry.egui_dirty = false;
    }
    entry.handle.as_ref().map(|h| h.id())
}

/// Applies the current tool at a texture pixel. `first` starts a stroke.
fn apply_at(app: &mut BlockrustApp, texture: Uuid, px: (i64, i64), first: bool) {
    if !ensure_canvas(app, texture) {
        return;
    }
    let tool = app.paint.tool;
    if tool == PaintTool::Picker {
        if let Some(c) = app
            .paint
            .canvases
            .get(&texture)
            .and_then(|e| e.canvas.pick(px.0, px.1))
        {
            app.paint.color = Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3].max(1));
            app.set_status(format!(
                "Cor selecionada: #{:02x}{:02x}{:02x}",
                c[0], c[1], c[2]
            ));
        }
        return;
    }
    if first {
        app.begin_edit("Paint", Aspects::default().with_textures());
        app.paint.stroke = Some(Stroke { texture, last: px });
    }
    let Some(stroke) = &mut app.paint.stroke else {
        return;
    };
    if stroke.texture != texture {
        return;
    }
    let last = stroke.last;
    stroke.last = px;
    let brush = app.paint.brush(texture);
    let tolerance = app.paint.tolerance;
    let layer_index = app.paint.layer_of(texture);
    let Some(entry) = app.paint.canvases.get_mut(&texture) else {
        return;
    };
    let layer = layer_index.min(entry.canvas.layers.len().saturating_sub(1));
    match tool {
        PaintTool::Brush | PaintTool::Eraser => {
            entry.canvas.stroke(layer, last, px, &brush, !first)
        }
        PaintTool::Fill if first => {
            let color = if brush.opacity < 1.0 {
                let mut c = brush.color;
                c[3] = (c[3] as f32 * brush.opacity).round() as u8;
                c
            } else {
                brush.color
            };
            entry
                .canvas
                .fill_clipped(layer, px.0, px.1, color, tolerance, brush.clip);
        }
        _ => return,
    }
    entry.egui_dirty = true;
    if !app.paint.gpu_dirty.contains(&texture) {
        app.paint.gpu_dirty.push(texture);
    }
}

/// Ends the stroke when the mouse button is released: stores the canvas in
/// the project texture and records the undo step.
pub fn end_stroke_if_released(app: &mut BlockrustApp, ctx: &egui::Context) {
    if app.paint.stroke.is_none() || ctx.input(|i| i.pointer.primary_down()) {
        return;
    }
    let stroke = app.paint.stroke.take().expect("checked above");
    commit_canvas(app, stroke.texture);
    let label = std::mem::take(&mut app.edit_label);
    app.history.finish(&app.project, label, &Aspects::default());
}

/// Writes a canvas into its project texture.
fn commit_canvas(app: &mut BlockrustApp, texture: Uuid) {
    let Some(entry) = app.paint.canvases.get_mut(&texture) else {
        return;
    };
    let Some(t) = app.project.textures.iter_mut().find(|t| t.uuid == texture) else {
        return;
    };
    entry.canvas.write_to(t);
    entry.fingerprint = bb_render::textures::fingerprint(t);
    app.textures_changed();
}

/// Runs a layer operation as one undo step.
fn edit_canvas(
    app: &mut BlockrustApp,
    texture: Uuid,
    label: &str,
    f: impl FnOnce(&mut Canvas, &mut usize),
) {
    if !ensure_canvas(app, texture) {
        return;
    }
    app.history
        .begin(&app.project, Aspects::default().with_textures());
    let mut layer = app.paint.layer_of(texture);
    if let Some(entry) = app.paint.canvases.get_mut(&texture) {
        layer = layer.min(entry.canvas.layers.len().saturating_sub(1));
        f(&mut entry.canvas, &mut layer);
        entry.egui_dirty = true;
    }
    app.paint.active_layer.insert(texture, layer);
    commit_canvas(app, texture);
    app.history.finish(&app.project, label, &Aspects::default());
}

/// Texture pixel under a UV coordinate.
fn uv_to_pixel(app: &BlockrustApp, texture: Uuid, uv: [f64; 2]) -> Option<(i64, i64)> {
    let t = app.project.texture(texture)?;
    let canvas = &app.paint.canvases.get(&texture)?.canvas;
    let (uw, uh) = app.project.uv_size(Some(t));
    Some((
        (uv[0] * canvas.width as f64 / uw).floor() as i64,
        (uv[1] * canvas.height as f64 / uh).floor() as i64,
    ))
}

/// Painting in the 2D texture view.
pub fn uv_canvas_interact(
    app: &mut BlockrustApp,
    ui: &egui::Ui,
    response: &egui::Response,
    tf: UvTransform,
    texture: Uuid,
) {
    let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    if !ensure_canvas(app, texture) {
        return;
    }
    draw_selection(app, ui, tf, texture);
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if app.paint.tool == PaintTool::Select {
        let (u, v) = tf.to_uv(pos);
        let Some(px) = uv_to_pixel(app, texture, [u, v]) else {
            return;
        };
        if pressed {
            let start = match app.paint.select_start {
                Some((t, s)) if t == texture => s,
                _ => {
                    app.paint.select_start = Some((texture, px));
                    px
                }
            };
            let rect = [
                start.0.min(px.0),
                start.1.min(px.1),
                start.0.max(px.0) + 1,
                start.1.max(px.1) + 1,
            ];
            app.paint.selection = Some((texture, rect));
        } else if app.paint.select_start.take().is_some()
            && let Some((_, [x0, y0, x1, y1])) = app.paint.selection
        {
            app.set_status(format!(
                "Selected {}×{} px: tools stay inside, Del clears, Esc deselects",
                x1 - x0,
                y1 - y0
            ));
        }
        return;
    }
    let (u, v) = tf.to_uv(pos);
    let Some(px) = uv_to_pixel(app, texture, [u, v]) else {
        return;
    };
    // Brush outline under the cursor.
    if response.hovered()
        && let Some(t) = app.project.texture(texture)
        && let Some(canvas) = app.paint.canvas(texture)
    {
        let (uw, uh) = app.project.uv_size(Some(t));
        let (sx, sy) = (uw / canvas.width as f64, uh / canvas.height as f64);
        let size = app.paint.size as i64;
        let start = -(size - 1) / 2;
        let a = tf.to_screen((px.0 + start) as f64 * sx, (px.1 + start) as f64 * sy);
        let b = tf.to_screen(
            (px.0 + start + size) as f64 * sx,
            (px.1 + start + size) as f64 * sy,
        );
        let r = egui::Rect::from_two_pos(a, b);
        let stroke = egui::Stroke::new(1.0, Color32::WHITE);
        if app.paint.shape == bb_texture::BrushShape::Round && app.paint.tool != PaintTool::Fill {
            ui.painter()
                .circle_stroke(r.center(), r.width() / 2.0, stroke);
        } else {
            ui.painter()
                .rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
        }
    }
    if pressed {
        let first = app.paint.stroke.is_none();
        apply_at(app, texture, px, first);
    }
}

/// Dashed outline of the selection rectangle.
fn draw_selection(app: &BlockrustApp, ui: &egui::Ui, tf: UvTransform, texture: Uuid) {
    let Some([x0, y0, x1, y1]) = app.paint.clip_for(texture) else {
        return;
    };
    let (Some(t), Some(canvas)) = (app.project.texture(texture), app.paint.canvas(texture)) else {
        return;
    };
    let (uw, uh) = app.project.uv_size(Some(t));
    let (sx, sy) = (uw / canvas.width as f64, uh / canvas.height as f64);
    let a = tf.to_screen(x0 as f64 * sx, y0 as f64 * sy);
    let b = tf.to_screen(x1 as f64 * sx, y1 as f64 * sy);
    let rect = egui::Rect::from_two_pos(a, b);
    let painter = ui.painter();
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
        rect.left_top(),
    ];
    for w in corners.windows(2) {
        painter.extend(egui::Shape::dashed_line(
            &[w[0], w[1]],
            egui::Stroke::new(1.5, Color32::WHITE),
            4.0,
            3.0,
        ));
    }
}

/// Painting on the model in the viewport. Returns `true` when the pointer
/// is used for painting (so the camera does not orbit).
pub fn viewport_interact(
    app: &mut BlockrustApp,
    ui: &egui::Ui,
    response: &egui::Response,
    rect: egui::Rect,
) -> bool {
    let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    let shift = ui.input(|i| i.modifiers.shift);
    if !pressed || shift || app.paint.tool == PaintTool::Select {
        return app.paint.stroke.is_some();
    }
    let Some(pos) = ui.input(|i| i.pointer.interact_pos()) else {
        return false;
    };
    let ndc = glam::Vec2::new(
        (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0,
        1.0 - (pos.y - rect.min.y) / rect.height() * 2.0,
    );
    let (origin, dir) = app.camera.ray(ndc, rect.width() / rect.height().max(1.0));
    let Some(hit) = bb_render::pick::pick_paint(&app.project, origin, dir) else {
        // Started on empty space: let the camera orbit.
        return app.paint.stroke.is_some();
    };
    let Some(texture) = hit.texture else {
        if app.paint.stroke.is_none() {
            app.set_status("Esta face não tem textura: aplique ou crie uma no painel Texturas");
        }
        return true;
    };
    if !ensure_canvas(app, texture) {
        return true;
    }
    if let Some(px) = uv_to_pixel(app, texture, hit.uv) {
        let first = app.paint.stroke.is_none();
        apply_at(app, texture, px, first);
    }
    true
}

/// Uploads painted textures to the viewport (call before rendering).
pub fn take_gpu_updates(app: &mut BlockrustApp) -> Vec<(Uuid, image::RgbaImage)> {
    let ids = std::mem::take(&mut app.paint.gpu_dirty);
    ids.into_iter()
        .filter_map(|u| app.paint.composite(u).map(|img| (u, img)))
        .collect()
}

/// Tool buttons, color, size and opacity (shown in the texture view header).
pub fn toolbar(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    if matches!(app.paint.tool, PaintTool::Brush | PaintTool::Eraser) {
        if app.paint.shape == bb_texture::BrushShape::Round {
            ui.add(
                egui::Slider::new(&mut app.paint.softness, 0.0..=1.0)
                    .text("Suavidade")
                    .fixed_decimals(2),
            );
        }
        egui::ComboBox::from_id_salt("brush_shape")
            .width(70.0)
            .selected_text(match app.paint.shape {
                bb_texture::BrushShape::Square => "Square",
                bb_texture::BrushShape::Round => "Round",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut app.paint.shape,
                    bb_texture::BrushShape::Square,
                    "Square",
                );
                ui.selectable_value(&mut app.paint.shape, bb_texture::BrushShape::Round, "Round");
            });
    }
    ui.add(
        egui::Slider::new(&mut app.paint.opacity, 0.0..=1.0)
            .text("Opacidade")
            .fixed_decimals(2),
    );
    ui.add(
        egui::DragValue::new(&mut app.paint.size)
            .range(1..=64)
            .prefix("Size "),
    );
    if app.paint.tool == PaintTool::Fill {
        ui.add(
            egui::DragValue::new(&mut app.paint.tolerance)
                .range(0..=255)
                .prefix("Tolerance "),
        );
    }
    egui::color_picker::color_edit_button_srgba(
        ui,
        &mut app.paint.color,
        egui::color_picker::Alpha::OnlyBlend,
    );
    ui.separator();
    for tool in PaintTool::ALL.iter().rev() {
        if ui
            .selectable_label(app.paint.tool == *tool, tool.label())
            .on_hover_text(format!("{} ({})", tool.label(), tool.key_hint()))
            .clicked()
        {
            app.paint.tool = *tool;
        }
    }
}

/// Layers of the active texture (right panel in Paint mode).
pub fn layers_panel(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let Some(texture) = crate::uv_panel::active_texture(app).map(|t| t.uuid) else {
        ui.weak("Nenhuma textura. Crie ou importe uma no painel Texturas.");
        return;
    };
    if !ensure_canvas(app, texture) {
        return;
    }
    let canvas = app.paint.canvas(texture).cloned().expect("ensured above");
    let active = app.paint.layer_of(texture).min(canvas.layers.len() - 1);
    if !canvas.layers_enabled {
        ui.weak("Esta textura tem uma única imagem.");
        if ui.button("Ativar camadas").clicked() {
            edit_canvas(app, texture, "Ativar camadas", |c, _| c.enable_layers());
        }
        return;
    }
    // Top layer first, like Blockbench's list.
    for i in (0..canvas.layers.len()).rev() {
        let layer = &canvas.layers[i];
        ui.horizontal(|ui| {
            let eye = if layer.visible { "Hide" } else { "Show" };
            if ui.small_button(eye).clicked() {
                edit_canvas(app, texture, "Toggle Layer", |c, _| {
                    c.layers[i].visible = !c.layers[i].visible
                });
            }
            if ui.selectable_label(i == active, &layer.name).clicked() {
                app.paint.active_layer.insert(texture, i);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("{}%", layer.opacity.round()));
            });
        });
    }
    ui.add_space(4.0);
    let layer = &canvas.layers[active];
    let mut opacity = layer.opacity;
    let mut blend = layer.blend_mode.clone();
    let mut name = layer.name.clone();
    egui::Grid::new("layer_props")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Nome");
            ui.text_edit_singleline(&mut name);
            ui.end_row();
            ui.label("Opacidade");
            ui.add(egui::Slider::new(&mut opacity, 0.0..=100.0).fixed_decimals(0));
            ui.end_row();
            ui.label("Mesclagem");
            egui::ComboBox::from_id_salt("blend_mode")
                .selected_text(&blend)
                .show_ui(ui, |ui| {
                    for m in [
                        "default",
                        "multiply",
                        "add",
                        "screen",
                        "darken",
                        "lighten",
                        "difference",
                    ] {
                        ui.selectable_value(&mut blend, m.to_string(), m);
                    }
                });
            ui.end_row();
        });
    if opacity != layer.opacity || blend != layer.blend_mode || name != layer.name {
        // Sliders change continuously: record one step when the drag ends.
        app.begin_edit("Layer Properties", Aspects::default().with_textures());
        if let Some(entry) = app.paint.canvases.get_mut(&texture) {
            let l = &mut entry.canvas.layers[active];
            l.opacity = opacity;
            l.blend_mode = blend;
            l.name = name;
            entry.egui_dirty = true;
        }
        app.paint.gpu_dirty.push(texture);
        commit_canvas(app, texture);
    }
    ui.horizontal(|ui| {
        if ui.button("+ Layer").clicked() {
            edit_canvas(app, texture, "Add Layer", |c, active| {
                *active = c.add_layer(*active)
            });
        }
        let n = canvas.layers.len();
        if ui.add_enabled(n > 1, egui::Button::new("Apagar")).clicked() {
            edit_canvas(app, texture, "Delete Layer", |c, active| {
                c.layers.remove(*active);
                *active = active.saturating_sub(1);
            });
        }
        if ui
            .add_enabled(active + 1 < n, egui::Button::new("Subir"))
            .clicked()
        {
            edit_canvas(app, texture, "Move Layer", |c, active| {
                c.layers.swap(*active, *active + 1);
                *active += 1;
            });
        }
        if ui
            .add_enabled(active > 0, egui::Button::new("Descer"))
            .clicked()
        {
            edit_canvas(app, texture, "Move Layer", |c, active| {
                c.layers.swap(*active, *active - 1);
                *active -= 1;
            });
        }
    });
}

/// Paint mode shortcuts.
pub fn shortcuts(app: &mut BlockrustApp, ctx: &egui::Context) {
    let key = |k: egui::Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
    if key(egui::Key::B) {
        app.paint.tool = PaintTool::Brush;
    }
    if key(egui::Key::E) {
        app.paint.tool = PaintTool::Eraser;
    }
    if key(egui::Key::G) {
        app.paint.tool = PaintTool::Fill;
    }
    if key(egui::Key::I) {
        app.paint.tool = PaintTool::Picker;
    }
    if key(egui::Key::M) {
        app.paint.tool = PaintTool::Select;
    }
    if key(egui::Key::Escape) {
        app.paint.selection = None;
    }
    // In Paint mode Delete acts on pixels, never on elements.
    if (key(egui::Key::Delete) || key(egui::Key::Backspace))
        && let Some((texture, rect)) = app.paint.selection
    {
        edit_canvas(app, texture, "Delete Pixels", |c, layer| {
            c.clear_rect(*layer, rect)
        });
        app.paint.gpu_dirty.push(texture);
    }
}
