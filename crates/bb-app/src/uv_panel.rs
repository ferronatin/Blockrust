//! UV editor: shows the texture of the selected element with its face UVs
//! on top. Faces can be dragged to move their UVs, cube faces resized by
//! their corner handle, and box UV cubes moved by their UV offset. In Paint
//! mode the same canvas is used to paint on the texture (see `paint.rs`).

use bb_core::Texture;
use bb_core::element::{Element, FaceDirection, FaceTexture};
use bb_history::Aspects;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::app::{BlockrustApp, Mode};

#[derive(Default)]
pub struct UvView {
    pub zoom: f32,
    pub pan: Vec2,
    drag: Option<UvDrag>,
}

#[derive(Clone)]
enum UvTarget {
    Face(FaceDirection),
    Corner(FaceDirection),
    BoxOffset,
    MeshFaces(Vec<String>),
}

struct UvDrag {
    element: Element,
    target: UvTarget,
    start: Pos2,
}

/// Mapping between UV units and screen points for the current view.
#[derive(Clone, Copy)]
pub struct UvTransform {
    pub origin: Pos2,
    pub scale: f32,
}

impl UvTransform {
    pub fn to_screen(self, u: f64, v: f64) -> Pos2 {
        self.origin + Vec2::new(u as f32, v as f32) * self.scale
    }
    pub fn to_uv(self, p: Pos2) -> (f64, f64) {
        let d = (p - self.origin) / self.scale;
        (d.x as f64, d.y as f64)
    }
}

fn face_color(dir: FaceDirection) -> Color32 {
    match dir {
        FaceDirection::East | FaceDirection::West => Color32::from_rgb(0xf5, 0x5d, 0x6f),
        FaceDirection::Up | FaceDirection::Down => Color32::from_rgb(0x5c, 0xe0, 0x6d),
        FaceDirection::North | FaceDirection::South => Color32::from_rgb(0x5d, 0x9b, 0xff),
    }
}

fn face_letter(dir: FaceDirection) -> &'static str {
    match dir {
        FaceDirection::East => "E",
        FaceDirection::West => "W",
        FaceDirection::Up => "U",
        FaceDirection::Down => "D",
        FaceDirection::South => "S",
        FaceDirection::North => "N",
    }
}

/// The single selected cube or mesh, if any.
pub fn active_element(app: &BlockrustApp) -> Option<&Element> {
    if let Some(edit) = &app.mesh_edit {
        return app.project.element(edit.mesh);
    }
    match app.selection.as_slice() {
        [one] => app
            .project
            .element(*one)
            .filter(|e| e.as_cube().is_some() || e.as_mesh().is_some()),
        _ => None,
    }
}

/// The texture shown in the editor: the one used by the active element, or
/// the texture picked in the textures panel, or the first texture.
pub fn active_texture(app: &BlockrustApp) -> Option<&Texture> {
    let from_element = active_element(app).and_then(|e| {
        let refs: Vec<&FaceTexture> = match e {
            Element::Cube(c) => c.faces.iter().map(|f| &f.texture).collect(),
            Element::Mesh(m) => m.faces.iter().map(|(_, f)| &f.texture).collect(),
            Element::Other(_) => Vec::new(),
        };
        refs.into_iter().find_map(|t| match t {
            FaceTexture::Texture(u) => app.project.texture(*u),
            _ => None,
        })
    });
    from_element
        .or_else(|| app.active_texture.and_then(|u| app.project.texture(u)))
        .or_else(|| app.project.textures.first())
}

/// The UV editor / 2D paint view without its header (the panel draws it).
pub fn show_body(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    show_inner(app, ui, false);
}

#[allow(dead_code)]
pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    show_inner(app, ui, true);
}

fn show_inner(app: &mut BlockrustApp, ui: &mut egui::Ui, header: bool) {
    let texture = active_texture(app).cloned();
    let (uv_w, uv_h) = app.project.uv_size(texture.as_ref());
    let element = active_element(app).cloned();

    if header {
        ui.horizontal(|ui| {
            ui.strong(if app.mode == Mode::Paint {
                "Texture"
            } else {
                "UV Editor"
            });
            if let Some(t) = &texture {
                ui.weak(&t.name);
            }
            ui.weak(format!("{uv_w} × {uv_h}"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Fit").clicked() {
                    app.uv_view.zoom = 1.0;
                    app.uv_view.pan = Vec2::ZERO;
                }
                if app.mode == Mode::Paint {
                    crate::paint::toolbar(app, ui);
                }
            });
        });
    }

    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, crate::theme::BACK);
    if app.uv_view.zoom <= 0.0 {
        app.uv_view.zoom = 1.0;
    }

    // Zoom around the pointer, pan with the middle/right button.
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let factor = 1.1f32.powf(scroll / 50.0);
            let new_zoom = (app.uv_view.zoom * factor).clamp(0.2, 64.0);
            if let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                let c = rect.center() + app.uv_view.pan;
                app.uv_view.pan += (p - c) * (1.0 - new_zoom / app.uv_view.zoom);
            }
            app.uv_view.zoom = new_zoom;
        }
    }
    if response.dragged_by(egui::PointerButton::Middle)
        || response.dragged_by(egui::PointerButton::Secondary)
    {
        app.uv_view.pan += response.drag_delta();
    }

    let fit = ((rect.width() - 16.0) / uv_w as f32)
        .min((rect.height() - 16.0) / uv_h as f32)
        .max(0.01);
    let scale = fit * app.uv_view.zoom;
    let size = Vec2::new(uv_w as f32, uv_h as f32) * scale;
    let origin = rect.center() + app.uv_view.pan - size / 2.0;
    let tf = UvTransform { origin, scale };
    let canvas = Rect::from_min_size(origin, size);

    // Checkerboard behind transparent pixels, then the texture.
    painter.rect_filled(canvas, 0.0, Color32::from_gray(52));
    let dir = app.project_dir();
    let handle = match (&texture, app.mode) {
        (Some(t), Mode::Paint) => crate::paint::canvas_texture(app, ui.ctx(), t),
        (Some(t), _) => app
            .thumbnails
            .get(ui.ctx(), t, dir.as_deref())
            .map(|(h, _)| h.id()),
        _ => None,
    };
    if let Some(id) = handle {
        painter.image(
            id,
            canvas,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    // Pixel grid when zoomed in enough.
    if scale >= 8.0 {
        let grid = Stroke::new(1.0, Color32::from_white_alpha(18));
        for x in 0..=(uv_w as usize) {
            let sx = origin.x + x as f32 * scale;
            painter.line_segment(
                [Pos2::new(sx, canvas.top()), Pos2::new(sx, canvas.bottom())],
                grid,
            );
        }
        for y in 0..=(uv_h as usize) {
            let sy = origin.y + y as f32 * scale;
            painter.line_segment(
                [Pos2::new(canvas.left(), sy), Pos2::new(canvas.right(), sy)],
                grid,
            );
        }
    }
    painter.rect_stroke(
        canvas,
        0.0,
        Stroke::new(1.0, Color32::from_gray(90)),
        StrokeKind::Outside,
    );

    if app.mode == Mode::Paint {
        if let Some(t) = &texture {
            crate::paint::uv_canvas_interact(app, ui, &response, tf, t.uuid);
        }
        return;
    }
    let Some(element) = element else {
        painter.text(
            rect.center_bottom() - Vec2::new(0.0, 12.0),
            egui::Align2::CENTER_BOTTOM,
            "Selecione um cubo ou malha para editar a UV",
            egui::FontId::proportional(12.0),
            Color32::from_gray(140),
        );
        return;
    };

    // A drag is recognised a few pixels after the press, so hit-test where
    // the button went down.
    let pointer = if response.drag_started() {
        ui.input(|i| i.pointer.press_origin())
    } else {
        ui.input(|i| i.pointer.hover_pos())
    };
    let mut hovered: Option<UvTarget> = None;
    match &element {
        Element::Cube(c) => {
            for dir in FaceDirection::ALL {
                if c.face(dir).texture == FaceTexture::Disabled {
                    continue;
                }
                let uv = c.effective_uv(dir);
                let r = Rect::from_two_pos(tf.to_screen(uv[0], uv[1]), tf.to_screen(uv[2], uv[3]));
                let color = face_color(dir);
                painter.rect_filled(r, 0.0, color.gamma_multiply(0.18));
                painter.rect_stroke(r, 0.0, Stroke::new(1.5, color), StrokeKind::Inside);
                painter.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    face_letter(dir),
                    egui::FontId::proportional(11.0),
                    color,
                );
                let corner = tf.to_screen(uv[2], uv[3]);
                if !c.box_uv {
                    painter.circle_filled(corner, 3.5, color);
                }
                if let Some(p) = pointer {
                    if !c.box_uv && p.distance(corner) < 7.0 {
                        hovered = Some(UvTarget::Corner(dir));
                    } else if hovered.is_none() && r.contains(p) {
                        hovered = Some(if c.box_uv {
                            UvTarget::BoxOffset
                        } else {
                            UvTarget::Face(dir)
                        });
                    }
                }
            }
        }
        Element::Mesh(m) => {
            let editing = app.mesh_edit.as_ref().filter(|e| e.mesh == m.uuid);
            for (key, face) in &m.faces {
                let pts: Vec<Pos2> = m
                    .sorted_vertices(face)
                    .iter()
                    .map(|k| {
                        let uv = face.uv_of(k);
                        tf.to_screen(uv[0], uv[1])
                    })
                    .collect();
                if pts.len() < 3 {
                    continue;
                }
                let selected = editing.is_some_and(|e| e.faces.contains(key));
                let color = if selected {
                    Color32::from_rgb(0xff, 0x9e, 0x33)
                } else {
                    Color32::from_rgb(0x8c, 0xb4, 0xff)
                };
                painter.add(egui::Shape::closed_line(
                    pts.clone(),
                    Stroke::new(1.5, color),
                ));
                if let Some(p) = pointer
                    && hovered.is_none()
                    && point_in_polygon(p, &pts)
                {
                    // In edit mode with a face selection, drag moves all selected faces.
                    let keys = match editing {
                        Some(e) if e.faces.contains(key) => e.faces.clone(),
                        _ => vec![key.clone()],
                    };
                    hovered = Some(UvTarget::MeshFaces(keys));
                }
            }
        }
        Element::Other(_) => {}
    }
    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    // Start a drag.
    if response.drag_started_by(egui::PointerButton::Primary)
        && let (Some(target), Some(p)) = (hovered, pointer)
    {
        app.begin_edit("Edit UV", Aspects::elements([element.uuid()]));
        app.uv_view.drag = Some(UvDrag {
            element: element.clone(),
            target,
            start: p,
        });
    }
    if let Some(drag) = &app.uv_view.drag {
        if let Some(p) = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.hover_pos()))
        {
            let (du, dv) = tf.to_uv(p);
            let (su, sv) = tf.to_uv(drag.start);
            // Snap to whole texture pixels.
            let snap = |v: f64| v.round();
            let (du, dv) = (snap(du - su), snap(dv - sv));
            let moved = apply_drag(&drag.element, &drag.target, du, dv);
            let id = moved.uuid();
            if app.project.element(id) != Some(&moved) {
                if let Some(target) = app.project.element_mut(id) {
                    *target = moved;
                }
                app.changed();
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            app.uv_view.drag = None;
        }
    }
}

fn apply_drag(original: &Element, target: &UvTarget, du: f64, dv: f64) -> Element {
    let mut e = original.clone();
    match (&mut e, target) {
        (Element::Cube(c), UvTarget::Face(dir)) => {
            let uv = &mut c.face_mut(*dir).uv;
            uv[0] += du;
            uv[2] += du;
            uv[1] += dv;
            uv[3] += dv;
        }
        (Element::Cube(c), UvTarget::Corner(dir)) => {
            let uv = &mut c.face_mut(*dir).uv;
            uv[2] += du;
            uv[3] += dv;
        }
        (Element::Cube(c), UvTarget::BoxOffset) => {
            c.uv_offset[0] += du;
            c.uv_offset[1] += dv;
            c.apply_box_uv();
        }
        (Element::Mesh(m), UvTarget::MeshFaces(keys)) => {
            for (k, face) in m.faces.iter_mut() {
                if keys.contains(k) {
                    for (_, uv) in face.uv.iter_mut() {
                        uv[0] += du;
                        uv[1] += dv;
                    }
                }
            }
        }
        _ => {}
    }
    e
}

fn point_in_polygon(p: Pos2, pts: &[Pos2]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}
