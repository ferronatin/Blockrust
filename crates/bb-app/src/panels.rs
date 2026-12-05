//! Contents of Blockbench's panels (UV, Texturas, Transformar, Elemento,
//! Organizador, Cor, Paleta, Animações, Quadro, Osso, Linha do tempo, ...).

use bb_core::element::Element;
use bb_history::Aspects;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use crate::app::{BlockrustApp, Mode};
use crate::theme as t;

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui, id: &str) {
    match id {
        "uv" => uv(app, ui),
        "textures" => {
            panel_toolbar(app, ui, "texturelist");
            scroll(ui, id, |ui| crate::textures_panel::show(app, ui));
        }
        "layers" => scroll(ui, id, |ui| crate::paint::layers_panel(app, ui)),
        "transform" => transform(app, ui),
        "element" => scroll(ui, id, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    crate::properties_panel::show(app, ui);
                });
        }),
        "outliner" => {
            panel_toolbar(app, ui, "outliner");
            crate::outliner_panel::show(app, ui);
        }
        "color" => color(app, ui),
        "palette" => palette(app, ui),
        "animations" => animations(app, ui),
        "keyframe" => scroll(ui, id, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    crate::anim_panel::properties(app, ui);
                });
        }),
        "variable_placeholders" => placeholders(app, ui),
        "bone" => bone(app, ui),
        "display" => display(app, ui),
        "timeline" => timeline(app, ui),
        _ => {}
    }
}

fn scroll(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(("panel_scroll", id))
        .auto_shrink([false, false])
        .show(ui, add);
}

/// The toolbar row under a panel header.
fn panel_toolbar(app: &mut BlockrustApp, ui: &mut egui::Ui, bar: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4.0, 2.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 0.0;
    crate::shell::toolbar(app, &mut row, bar);
}

// ------------------------------------------------------------------ UV --

fn uv(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let full = ui.available_rect_before_wrap();
    let bottom = if app.mode == Mode::Edit { 64.0 } else { 34.0 };
    let editor = Rect::from_min_max(
        full.min + Vec2::new(4.0, 2.0),
        Pos2::new(full.right() - 4.0, full.bottom() - bottom),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(editor));
    crate::uv_panel::show_body(app, &mut child);
    // Below the editor: UV inputs and the UV toolbar (Edit), or the zoom (Paint).
    let below = Rect::from_min_max(Pos2::new(full.left(), editor.bottom() + 2.0), full.max);
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(below)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    if app.mode == Mode::Edit {
        row.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(4.0);
            let w = (ui.available_width() - 48.0) / 2.0;
            for v in [0.0f64, 0.0] {
                let (r, _) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::hover());
                ui.painter().rect_filled(r, 0.0, t::BACK);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    bb_core::animation::format_number(v),
                    FontId::proportional(15.0),
                    t::TEXT,
                );
            }
            crate::shell::tool_button(ui, "content_copy", "Copiar", false, false);
        });
        let (rect, _) =
            row.allocate_exact_size(Vec2::new(row.available_width(), 32.0), Sense::hover());
        let mut tb = row.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(Vec2::new(4.0, 1.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        tb.spacing_mut().item_spacing.x = 0.0;
        crate::shell::toolbar(app, &mut tb, "uv_editor");
    } else {
        row.horizontal(|ui| {
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(Vec2::new(w - 40.0, 28.0), Sense::hover());
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{:.0}%", app.uv_view.zoom * 100.0),
                FontId::proportional(15.0),
                t::SUBTLE,
            );
            crate::shell::tool_button(ui, "content_copy", "", false, false);
        });
    }
}

// ----------------------------------------------------------- Transformar --

const AXIS: [Color32; 3] = [t::AXIS_X, t::AXIS_Y, t::AXIS_Z];

/// Blockbench numeric slider: a flat field with a colored corner mark,
/// drag to change, click to type.
fn num_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut f64,
    axis: Option<usize>,
    width: f32,
    speed: f64,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click_and_drag());
    let editing = ui.memory(|m| m.data.get_temp::<String>(id)).is_some();
    let mut changed = false;
    let painter = ui.painter().clone();
    painter.rect_filled(
        rect,
        0.0,
        if resp.hovered() || editing {
            t::ELEVATED
        } else {
            t::BACK
        },
    );
    if let Some(a) = axis {
        let c = rect.right_top();
        painter.add(egui::Shape::convex_polygon(
            vec![c, c + Vec2::new(-7.0, 0.0), c + Vec2::new(0.0, 7.0)],
            AXIS[a],
            Stroke::NONE,
        ));
    }
    if editing {
        let mut text = ui
            .memory(|m| m.data.get_temp::<String>(id))
            .unwrap_or_default();
        let edit = ui.put(
            rect,
            egui::TextEdit::singleline(&mut text)
                .align(Align2::CENTER_CENTER)
                .frame(egui::Frame::NONE),
        );
        edit.request_focus();
        let done = edit.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Enter));
        if done {
            if let Ok(v) = text.trim().replace(',', ".").parse::<f64>() {
                *value = v;
                changed = true;
            }
            ui.memory_mut(|m| m.data.remove::<String>(id));
        } else {
            ui.memory_mut(|m| m.data.insert_temp(id, text));
        }
        return changed;
    }
    let shown = (*value * 1000.0).round() / 1000.0;
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        bb_core::animation::format_number(shown),
        FontId::proportional(15.0),
        t::TEXT,
    );
    if resp.dragged() {
        let d = resp.drag_delta().x as f64;
        if d != 0.0 {
            let step = if ui.input(|i| i.modifiers.shift) {
                speed * 0.25
            } else {
                speed
            };
            *value += d * step;
            *value = (*value / step).round() * step;
            changed = true;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    if resp.clicked() {
        ui.memory_mut(|m| {
            m.data
                .insert_temp(id, bb_core::animation::format_number(shown))
        });
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 && ui.input(|i| i.modifiers.alt) {
            *value += scroll.signum() as f64 * speed;
            changed = true;
        }
    }
    changed
}

fn row_label(ui: &mut egui::Ui, text: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0), Sense::hover());
    ui.painter().text(
        r.left_center() + Vec2::new(10.0, 1.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(15.0),
        t::SUBTLE,
    );
}

/// Three axis fields plus an optional trailing icon button.
fn vec_row(
    ui: &mut egui::Ui,
    id: &str,
    v: &mut [f64; 3],
    speed: f64,
    trailing: Option<(&str, &str)>,
) -> (bool, bool) {
    let mut changed = false;
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(1.0);
        let w = 72.0;
        for (i, item) in v.iter_mut().enumerate() {
            changed |= num_field(ui, egui::Id::unique((id, i)), item, Some(i), w, speed);
        }
        if let Some((icon, tip)) = trailing {
            clicked = crate::shell::tool_button(ui, icon, tip, false, true).clicked();
        }
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
        crate::theme::paint_icon(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(r.right() - 8.0, r.center().y),
                Vec2::new(10.0, 20.0),
            ),
            "more_vert",
            17.0,
            t::SUBTLE,
        );
    });
    (changed, clicked)
}

fn transform(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let Some(&first) = app.selection.first() else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;
    // Group (bone).
    if let Some(g) = app.project.group(first).cloned() {
        let mut origin = g.origin;
        let mut rotation = g.rotation;
        row_label(ui, "Ponto de Pivô");
        let (c1, _) = vec_row(
            ui,
            "group_origin",
            &mut origin,
            1.0,
            Some(("center_focus_strong", "Origem para geometria")),
        );
        row_label(ui, "Rotação");
        let (c2, _) = vec_row(ui, "group_rotation", &mut rotation, 1.0, None);
        if c1 || c2 {
            app.begin_edit("Change Group", Aspects::groups([first]));
            if let Some(g) = app.project.group_mut(first) {
                g.origin = origin;
                g.rotation = rotation;
            }
            app.changed();
        }
        return;
    }
    let Some(element) = app.project.element(first).cloned() else {
        return;
    };
    match element {
        Element::Cube(c) => {
            let mut pos = c.from;
            let mut size = [0, 1, 2].map(|i| c.to[i] - c.from[i]);
            let mut origin = c.origin;
            let mut rotation = c.rotation;
            let mut inflate = c.inflate;
            row_label(ui, "Posição");
            let (cp, _) = vec_row(
                ui,
                "cube_pos",
                &mut pos,
                1.0,
                Some(("shuffle", "Move Individual Positions")),
            );
            row_label(ui, "Tamanho");
            let mut cs = false;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(1.0);
                for (i, s) in size.iter_mut().enumerate() {
                    cs |= num_field(
                        ui,
                        egui::Id::unique(("cube_size", i)),
                        s,
                        Some(i),
                        72.0,
                        1.0,
                    );
                }
                cs |= num_field(
                    ui,
                    egui::Id::unique("cube_inflate"),
                    &mut inflate,
                    None,
                    72.0,
                    0.1,
                );
            });
            row_label(ui, "Ponto de Pivô");
            let (co, center) = vec_row(
                ui,
                "cube_origin",
                &mut origin,
                1.0,
                Some(("center_focus_strong", "Origem para geometria")),
            );
            row_label(ui, "Rotação");
            let step = if app.project.rotates_cubes_like_java() {
                22.5
            } else {
                1.0
            };
            let (cr, _) = vec_row(ui, "cube_rot", &mut rotation, step, None);
            if center {
                origin = [0, 1, 2].map(|i| (c.from[i] + c.to[i]) / 2.0);
            }
            if cp || cs || co || cr || center {
                let delta = [0, 1, 2].map(|i| pos[i] - c.from[i]);
                app.begin_edit("Change Cube", Aspects::elements([first]));
                if let Some(Element::Cube(cube)) = app.project.element_mut(first) {
                    for i in 0..3 {
                        cube.from[i] = c.from[i] + delta[i];
                        cube.to[i] = cube.from[i] + size[i].max(0.0);
                    }
                    cube.origin = origin;
                    cube.rotation = rotation;
                    cube.inflate = inflate;
                }
                app.changed();
            }
        }
        Element::Mesh(m) => {
            let mut origin = m.origin;
            let mut rotation = m.rotation;
            row_label(ui, "Ponto de Pivô");
            let (c1, _) = vec_row(ui, "mesh_origin", &mut origin, 1.0, None);
            row_label(ui, "Rotação");
            let (c2, _) = vec_row(ui, "mesh_rot", &mut rotation, 1.0, None);
            if c1 || c2 {
                app.begin_edit("Change Mesh", Aspects::elements([first]));
                if let Some(Element::Mesh(mesh)) = app.project.element_mut(first) {
                    mesh.origin = origin;
                    mesh.rotation = rotation;
                }
                app.changed();
            }
        }
        Element::Other(o) => {
            if o.data.contains_key("position") {
                let mut p = o.position();
                row_label(ui, "Posição");
                let (c, _) = vec_row(ui, "other_pos", &mut p, 1.0, None);
                if c {
                    app.begin_edit("Move", Aspects::elements([first]));
                    if let Some(Element::Other(x)) = app.project.element_mut(first) {
                        x.set_position(p);
                    }
                    app.changed();
                }
            }
        }
    }
}

// ------------------------------------------------------------ Cor / Paleta --

fn color(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        let (sw, _) = ui.allocate_exact_size(Vec2::new(34.0, 36.0), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_min_size(sw.min + Vec2::new(10.0, 12.0), Vec2::splat(22.0)),
            2.0,
            Color32::BLACK,
        );
        let front = Rect::from_min_size(sw.min, Vec2::splat(30.0));
        ui.painter().rect_filled(front, 3.0, app.paint.color);
        ui.painter().rect_stroke(
            front,
            3.0,
            Stroke::new(2.0, t::LIGHT),
            egui::StrokeKind::Inside,
        );
        let c = app.paint.color;
        let mut hex = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        let r = ui.add(
            egui::TextEdit::singleline(&mut hex)
                .font(FontId::monospace(16.0))
                .desired_width(190.0)
                .frame(egui::Frame::NONE),
        );
        if r.changed()
            && let Some(rgb) = parse_hex(&hex)
        {
            app.paint.color = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], c.a());
        }
    });
    ui.add_space(6.0);
    let mut hsva = egui::ecolor::Hsva::from(app.paint.color);
    let w = ui.available_width() - 28.0;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(w - 10.0, 238.0), Sense::click_and_drag());
        // Saturation/value square.
        let mut mesh = egui::Mesh::default();
        let n = 24;
        for yi in 0..=n {
            for xi in 0..=n {
                let s = xi as f32 / n as f32;
                let v = 1.0 - yi as f32 / n as f32;
                let col: Color32 = egui::ecolor::Hsva::new(hsva.h, s, v, 1.0).into();
                mesh.colored_vertex(
                    Pos2::new(
                        rect.left() + s * rect.width(),
                        rect.top() + (1.0 - v) * rect.height(),
                    ),
                    col,
                );
            }
        }
        for yi in 0..n {
            for xi in 0..n {
                let i = (yi * (n + 1) + xi) as u32;
                let row = (n + 1) as u32;
                mesh.add_triangle(i, i + 1, i + row);
                mesh.add_triangle(i + 1, i + row + 1, i + row);
            }
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        let marker = Pos2::new(
            rect.left() + hsva.s * rect.width(),
            rect.top() + (1.0 - hsva.v) * rect.height(),
        );
        ui.painter()
            .circle_stroke(marker, 5.0, Stroke::new(2.0, Color32::WHITE));
        if (resp.dragged() || resp.clicked())
            && let Some(p) = resp.interact_pointer_pos()
        {
            hsva.s = ((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            hsva.v = 1.0 - ((p.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            app.paint.color = hsva.into();
        }
        // Hue bar.
        let (bar, bresp) = ui.allocate_exact_size(Vec2::new(22.0, 238.0), Sense::click_and_drag());
        let mut mesh = egui::Mesh::default();
        for i in 0..=36 {
            let h = i as f32 / 36.0;
            let col: Color32 = egui::ecolor::Hsva::new(1.0 - h, 1.0, 1.0, 1.0).into();
            let y = bar.top() + h * bar.height();
            mesh.colored_vertex(Pos2::new(bar.left(), y), col);
            mesh.colored_vertex(Pos2::new(bar.right(), y), col);
            if i > 0 {
                let k = (i * 2) as u32;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k - 1, k + 1, k);
            }
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        let hy = bar.top() + (1.0 - hsva.h) * bar.height();
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(bar.left() - 1.0, hy - 6.0),
                Pos2::new(bar.left() + 7.0, hy),
                Pos2::new(bar.left() - 1.0, hy + 6.0),
            ],
            Color32::WHITE,
            Stroke::NONE,
        ));
        if (bresp.dragged() || bresp.clicked())
            && let Some(p) = bresp.interact_pointer_pos()
        {
            hsva.h = 1.0 - ((p.y - bar.top()) / bar.height()).clamp(0.0, 0.9999);
            app.paint.color = hsva.into();
        }
    });
    ui.add_space(6.0);
    // H / S / V fields.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let mut h = (hsva.h * 360.0).round() as f64;
        let mut s = (hsva.s * 100.0).round() as f64;
        let mut v = (hsva.v * 100.0).round() as f64;
        let mut changed = num_field(ui, egui::Id::unique("color_h"), &mut h, None, 72.0, 1.0);
        changed |= num_field(ui, egui::Id::unique("color_s"), &mut s, None, 72.0, 1.0);
        changed |= num_field(ui, egui::Id::unique("color_v"), &mut v, None, 72.0, 1.0);
        if changed {
            app.paint.color = egui::ecolor::Hsva::new(
                (h / 360.0).rem_euclid(1.0) as f32,
                (s / 100.0).clamp(0.0, 1.0) as f32,
                (v / 100.0).clamp(0.0, 1.0) as f32,
                1.0,
            )
            .into();
        }
        if crate::shell::tool_button(ui, "add", "Adicionar à paleta", false, true).clicked() {
            app.shell_palette_add();
        }
        crate::shell::tool_button(
            ui,
            "colorize",
            "Seletor de cores",
            app.paint.tool == crate::paint::PaintTool::Picker,
            true,
        )
        .clicked()
        .then(|| app.paint.tool = crate::paint::PaintTool::Picker);
    });
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let n = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([n(0)?, n(2)?, n(4)?])
}

/// Blockbench's default palette.
pub const DEFAULT_PALETTE: &[u32] = &[
    0x1a1a1b, 0x353637, 0x464849, 0x5d5f60, 0x757677, 0x868788, 0x979b9d, 0xb8bdbe, 0xdadedf,
    0xffffff, 0x9a080f, 0xb40a1a, 0xd21129, 0xef2142, 0xff5774, 0xbb7907, 0xcc9104, 0xedb508,
    0xfcd720, 0xfef364, 0x0d4417, 0x186f1e, 0x2a9a29, 0x4ac040, 0x7ce37c, 0x092f4d, 0x174b76,
    0x2a6fac, 0x3c90d4, 0x63b6f2, 0x4f1a1c, 0x7b2c1e, 0xa5492b, 0xc87041, 0xe8a777, 0x2a0e45,
    0x4b1a75, 0x6e2aa2, 0x8e47c6, 0xb27be3,
];

fn palette(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    panel_toolbar(app, ui, "palette");
    let colors: Vec<Color32> = app.palette_colors();
    let size = 26.0;
    let per_row = ((ui.available_width() - 8.0) / size).floor().max(1.0) as usize;
    for chunk in colors.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(4.0);
            for c in chunk {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
                ui.painter().rect_filled(r.shrink(1.0), 2.0, *c);
                if app.paint.color == *c {
                    ui.painter().rect_stroke(
                        r.shrink(1.0),
                        2.0,
                        Stroke::new(2.0, t::LIGHT),
                        egui::StrokeKind::Inside,
                    );
                }
                if resp.clicked() {
                    app.paint.color = *c;
                }
            }
        });
        ui.add_space(-4.0);
    }
}

impl BlockrustApp {
    pub fn palette_colors(&self) -> Vec<Color32> {
        let mut list: Vec<Color32> = DEFAULT_PALETTE
            .iter()
            .map(|h| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, *h as u8))
            .collect();
        if let Some(extra) = self.project.extra.get("palette").and_then(|v| v.as_array()) {
            for v in extra {
                if let Some(rgb) = v.as_str().and_then(parse_hex) {
                    list.push(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                }
            }
        }
        list
    }

    fn shell_palette_add(&mut self) {
        let c = self.paint.color;
        let hex = format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        let list = self
            .project
            .extra
            .entry("palette")
            .or_insert_with(|| serde_json::json!([]));
        if let Some(a) = list.as_array_mut()
            && !a.iter().any(|v| v.as_str() == Some(hex.as_str()))
        {
            a.push(serde_json::json!(hex));
        }
    }
}

// --------------------------------------------------------------- Animate --

fn animations(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    panel_toolbar(app, ui, "animations");
    if app.anim.current.is_none() {
        app.anim.current = app.project.animations.first().map(|a| a.uuid);
    }
    let list: Vec<(bb_core::Uuid, String, String)> = app
        .project
        .animations
        .iter()
        .map(|a| (a.uuid, a.name.clone(), a.loop_mode.clone()))
        .collect();
    scroll(ui, "animations", |ui| {
        for (id, name, loop_mode) in list {
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
            let selected = app.anim.current == Some(id);
            if selected {
                ui.painter().rect_filled(rect, 0.0, t::SELECTED);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, 0.0, t::ELEVATED);
            }
            let icon = match loop_mode.as_str() {
                "loop" => "loop",
                "hold" => "pause",
                _ => "arrow_right_alt",
            };
            crate::theme::paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(rect.left() + 18.0, rect.center().y),
                    Vec2::splat(20.0),
                ),
                "movie",
                19.0,
                t::TEXT,
            );
            ui.painter().text(
                Pos2::new(rect.left() + 36.0, rect.center().y),
                Align2::LEFT_CENTER,
                &name,
                FontId::proportional(15.5),
                if selected { t::LIGHT } else { t::TEXT },
            );
            crate::theme::paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(rect.right() - 16.0, rect.center().y),
                    Vec2::splat(20.0),
                ),
                icon,
                19.0,
                t::SUBTLE,
            );
            if resp.clicked() {
                app.anim.current = Some(id);
                app.anim.time = 0.0;
                app.anim.selected_keyframes.clear();
                app.changed();
            }
        }
        if let Some(index) = app
            .project
            .animations
            .iter()
            .position(|a| Some(a.uuid) == app.anim.current)
        {
            ui.add_space(8.0);
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    crate::anim_panel::animation_properties(app, ui, index);
                });
        }
    });
}

fn bone(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let Some(b) = crate::anim_panel::selected_bone(app) else {
        row_label(ui, "Ponto de Pivô");
        return;
    };
    if let Some(g) = app.project.group(b).cloned() {
        row_label(ui, "Ponto de Pivô");
        let mut origin = g.origin;
        let (c, _) = vec_row(ui, "bone_origin", &mut origin, 1.0, None);
        if c {
            app.begin_edit("Change Bone", Aspects::groups([b]));
            if let Some(g) = app.project.group_mut(b) {
                g.origin = origin;
            }
            app.changed();
        }
    } else if crate::anim_panel::is_null_object(app, b) {
        scroll(ui, "bone", |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    crate::properties_panel::null_object_settings(app, ui, b);
                });
        });
    }
}

fn placeholders(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    panel_toolbar(app, ui, "variable_placeholders");
    let mut text = app
        .project
        .extra
        .get("animation_variable_placeholders")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    ui.add_space(2.0);
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 0))
        .show(ui, |ui| {
            let r = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(8)
                    .hint_text("q.is_moving = 1\nv.attack = toggle('Ataque')"),
            );
            if r.changed() {
                app.project.extra.insert(
                    "animation_variable_placeholders".into(),
                    serde_json::Value::String(text),
                );
                app.changed();
            }
        });
}

fn timeline(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    // Toolbar: graph editor, filter, ... | play controls | speed.
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4.0, 2.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 0.0;
    for (icon, id, tip) in [
        (
            "timeline",
            "timeline_graph_editor",
            "Ativar editor de grafos",
        ),
        ("filter_list", "timeline_focus", "Filtrar canais"),
        ("notes", "select_effect_animator", "Efeitos animados"),
        (
            "sort",
            "bring_up_all_animations",
            "Mostrar todos os animadores",
        ),
        (
            "edit",
            "add_animation_controller",
            "Controlador de animações",
        ),
        ("flag", "add_marker", "Definir marcador"),
    ] {
        let sel = crate::actions::checked(app, id).unwrap_or(false)
            || (id == "add_animation_controller" && app.anim.show_controllers);
        if crate::shell::tool_button(
            &mut row,
            icon,
            tip,
            sel,
            crate::actions::enabled(app, id) || id == "add_animation_controller",
        )
        .clicked()
        {
            if id == "add_animation_controller" {
                app.anim.show_controllers = !app.anim.show_controllers;
            } else {
                let ctx = row.ctx().clone();
                crate::actions::run(app, id, &ctx);
            }
        }
    }
    let center_x = rect.center().x - 54.0;
    let gap = (center_x - row.cursor().left()).max(0.0);
    row.add_space(gap);
    if crate::shell::tool_button(
        &mut row,
        "skip_previous",
        "Pular para o início da animação",
        false,
        true,
    )
    .clicked()
    {
        app.anim.time = 0.0;
        app.changed();
    }
    let playing = app.anim.playing;
    if crate::shell::tool_button(
        &mut row,
        if playing { "pause" } else { "play_arrow" },
        "Iniciar animação (Espaço)",
        false,
        true,
    )
    .clicked()
    {
        crate::anim_panel::toggle_play(app);
    }
    if crate::shell::tool_button(
        &mut row,
        "skip_next",
        "Pular para o fim da animação",
        false,
        true,
    )
    .clicked()
    {
        let ctx = row.ctx().clone();
        crate::actions::run(app, "jump_to_timeline_end", &ctx);
    }
    let right = (rect.right() - 90.0 - row.cursor().left()).max(0.0);
    row.add_space(right);
    let (sr, _) = row.allocate_exact_size(Vec2::new(72.0, 28.0), Sense::hover());
    row.painter().rect_filled(sr, 0.0, t::BACK);
    row.painter().text(
        sr.center(),
        Align2::CENTER_CENTER,
        "100",
        FontId::proportional(15.0),
        t::TEXT,
    );
    let below = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom()), ui.max_rect().max);
    let mut body = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(below)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    body.set_clip_rect(below);
    crate::anim_panel::timeline_body(app, &mut body);
}

// --------------------------------------------------------------- Display --

pub const DISPLAY_SLOTS: &[(&str, &str, &str)] = &[
    (
        "thirdperson_righthand",
        "Terceira pessoa (direita)",
        "accessibility",
    ),
    (
        "thirdperson_lefthand",
        "Terceira pessoa (esquerda)",
        "accessibility",
    ),
    (
        "firstperson_righthand",
        "Primeira pessoa (direita)",
        "videocam",
    ),
    (
        "firstperson_lefthand",
        "Primeira pessoa (esquerda)",
        "videocam",
    ),
    ("head", "Cabeça", "person"),
    ("ground", "Chão", "icon-format_free"),
    ("fixed", "Moldura", "filter_frames"),
    ("gui", "Inventário", "border_all"),
    ("on_shelf", "Prateleira", "shelves"),
];

fn display(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    scroll(ui, "display", |ui| {
        ui.add_space(4.0);
        let current = app.display_slot.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            ui.add_space(4.0);
            for (id, name, icon) in DISPLAY_SLOTS {
                if crate::shell::tool_button(ui, icon, name, current == *id, true).clicked() {
                    app.display_slot = (*id).to_owned();
                    app.changed();
                }
            }
        });
        let slot = app.display_slot.clone();
        let name = DISPLAY_SLOTS
            .iter()
            .find(|s| s.0 == slot)
            .map_or("", |s| s.1);
        ui.add_space(6.0);
        row_label(ui, name);
        let mut data = app.display_transform(&slot);
        let before = data;
        row_label(ui, "Rotação");
        let (c1, _) = vec_row(ui, "display_rot", &mut data[0], 1.0, None);
        row_label(ui, "Translação");
        let (c2, _) = vec_row(ui, "display_pos", &mut data[1], 0.25, None);
        row_label(ui, "Escala");
        let (c3, _) = vec_row(ui, "display_scale", &mut data[2], 0.01, None);
        if (c1 || c2 || c3) && data != before {
            app.set_display_transform(&slot, data);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            if crate::shell::button(ui, "Redefinir", false).clicked() {
                app.set_display_transform(&slot, [[0.0; 3], [0.0; 3], [1.0; 3]]);
            }
        });
    });
}

impl BlockrustApp {
    /// `display` settings of a slot: [rotation, translation, scale].
    pub fn display_transform(&self, slot: &str) -> [[f64; 3]; 3] {
        let v = self.project.extra.get("display").and_then(|d| d.get(slot));
        let get = |key: &str, default: f64| -> [f64; 3] {
            let a = v.and_then(|s| s.get(key)).and_then(|a| a.as_array());
            [0, 1, 2].map(|i| {
                a.and_then(|a| a.get(i))
                    .and_then(|x| x.as_f64())
                    .unwrap_or(default)
            })
        };
        [
            get("rotation", 0.0),
            get("translation", 0.0),
            get("scale", 1.0),
        ]
    }

    pub fn set_display_transform(&mut self, slot: &str, data: [[f64; 3]; 3]) {
        self.begin_edit("Change Display", Aspects::default().with_project());
        let display = self
            .project
            .extra
            .entry("display")
            .or_insert_with(|| serde_json::json!({}));
        if let Some(o) = display.as_object_mut() {
            o.insert(
                slot.into(),
                serde_json::json!({"rotation": data[0], "translation": data[1], "scale": data[2]}),
            );
        }
        self.changed();
    }
}
