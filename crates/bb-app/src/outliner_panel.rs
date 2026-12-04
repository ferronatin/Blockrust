//! The outliner: the tree of groups and elements, with selection,
//! visibility toggles, folding and drag & drop to re-parent.

use bb_core::Uuid;
use bb_core::outliner::OutlinerNode;
use eframe::egui::{self, Color32, Sense, Stroke};

use crate::app::BlockrustApp;

/// Where a dragged node should go.
#[derive(Clone, Copy)]
enum Drop {
    Into(Uuid),
    Before { parent: Option<Uuid>, index: usize },
    Root,
}

enum Action {
    Select(Uuid, bool),
    ToggleOpen(Uuid, bool),
    ToggleVisible(Uuid),
    Move(Uuid, Drop),
}

const ROW_HEIGHT: f32 = 22.0;
const INDENT: f32 = 16.0;

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Outliner");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("+ Group")
                .on_hover_text("Add Group (Ctrl+G)")
                .clicked()
            {
                app.add_group();
            }
            if ui
                .small_button("+ Cube")
                .on_hover_text("Add Cube (Ctrl+N)")
                .clicked()
            {
                app.add_cube();
            }
        });
    });
    ui.separator();

    let tree = app.project.outliner.clone();
    let mut actions = Vec::new();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            rows(app, ui, &tree, None, 0, &mut actions);
            // Empty space below the tree: drop here to move to the root.
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(
                    ui.available_width(),
                    ui.available_height().max(ROW_HEIGHT * 2.0),
                ),
                Sense::click(),
            );
            if let Some(dragged) = response.dnd_hover_payload::<Uuid>() {
                ui.painter()
                    .hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, accent()));
                let _ = dragged;
            }
            if let Some(dragged) = response.dnd_release_payload::<Uuid>() {
                actions.push(Action::Move(*dragged, Drop::Root));
            }
            if response.clicked() {
                app.clear_selection();
            }
        });

    for action in actions {
        match action {
            Action::Select(u, additive) => app.select(u, additive),
            Action::ToggleOpen(u, open) => app.set_group_open(u, open),
            Action::ToggleVisible(u) => app.toggle_visibility(u),
            Action::Move(u, Drop::Into(g)) => app.move_node(u, Some(g), None),
            Action::Move(u, Drop::Before { parent, index }) => {
                // Removing the node first shifts later siblings up by one.
                let siblings = parent
                    .and_then(|p| bb_core::outliner::find(&app.project.outliner, p))
                    .map(|n| n.children().to_vec())
                    .unwrap_or_else(|| app.project.outliner.clone());
                let old = siblings.iter().position(|n| n.uuid() == u);
                let index = match old {
                    Some(o) if o < index => index - 1,
                    _ => index,
                };
                app.move_node(u, parent, Some(index));
            }
            Action::Move(u, Drop::Root) => app.move_node(u, None, None),
        }
    }
}

fn accent() -> Color32 {
    Color32::from_rgb(0x3e, 0x90, 0xff)
}

fn rows(
    app: &BlockrustApp,
    ui: &mut egui::Ui,
    nodes: &[OutlinerNode],
    parent: Option<Uuid>,
    depth: usize,
    actions: &mut Vec<Action>,
) {
    for (index, node) in nodes.iter().enumerate() {
        let uuid = node.uuid();
        let (is_group, is_open) = match node {
            OutlinerNode::Group { is_open, .. } => (true, *is_open),
            OutlinerNode::Element(_) => (false, false),
        };
        let (name, kind, visible) = if is_group {
            match app.project.group(uuid) {
                Some(g) => (g.name.as_str(), "group", g.visibility),
                None => continue,
            }
        } else {
            match app.project.element(uuid) {
                Some(e) => (e.name(), e.kind(), e.visible()),
                None => continue,
            }
        };
        let selected = app.selection.contains(&uuid);

        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), ROW_HEIGHT),
            Sense::click_and_drag(),
        );
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        if selected {
            painter.rect_filled(rect, 2.0, visuals.selection.bg_fill);
        } else if response.hovered() {
            painter.rect_filled(rect, 2.0, visuals.widgets.hovered.weak_bg_fill);
        }

        let mut x = rect.left() + 4.0 + depth as f32 * INDENT;
        let cy = rect.center().y;
        let text_color = if visible {
            visuals.text_color()
        } else {
            visuals.weak_text_color()
        };

        // Fold arrow.
        if is_group {
            let arrow_rect =
                egui::Rect::from_center_size(egui::pos2(x + 6.0, cy), egui::vec2(14.0, 14.0));
            let arrow = ui.interact(
                arrow_rect,
                ui.scope_id().with(("fold", uuid)),
                Sense::click(),
            );
            fold_arrow(&painter, arrow_rect.center(), is_open, text_color);
            if arrow.clicked() {
                actions.push(Action::ToggleOpen(uuid, !is_open));
            }
        }
        x += 14.0;

        type_icon(&painter, egui::pos2(x + 6.0, cy), kind);
        x += 18.0;
        painter.text(
            egui::pos2(x, cy),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(13.0),
            text_color,
        );

        // Visibility toggle at the right edge.
        let eye_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 14.0, cy),
            egui::vec2(18.0, 18.0),
        );
        let eye = ui.interact(eye_rect, ui.scope_id().with(("eye", uuid)), Sense::click());
        let eye_color = if eye.hovered() {
            visuals.strong_text_color()
        } else {
            visuals.weak_text_color()
        };
        eye_icon(&painter, eye_rect.center(), visible, eye_color);
        if eye.clicked() {
            actions.push(Action::ToggleVisible(uuid));
        }

        // Selection.
        if response.clicked() && !eye.hovered() {
            let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
            actions.push(Action::Select(uuid, additive));
        }
        if response.double_clicked() && is_group {
            actions.push(Action::ToggleOpen(uuid, !is_open));
        }

        // Drag & drop.
        if response.drag_started() {
            response.dnd_set_drag_payload(uuid);
        }
        if let Some(dragged) = response.dnd_hover_payload::<Uuid>()
            && *dragged != uuid
        {
            let pointer_y = ui.input(|i| i.pointer.hover_pos()).map_or(cy, |p| p.y);
            let into = is_group && (pointer_y - rect.top()) > rect.height() * 0.3;
            if into {
                painter.rect_stroke(
                    rect.shrink(1.0),
                    2.0,
                    Stroke::new(1.5, accent()),
                    egui::StrokeKind::Inside,
                );
            } else {
                painter.hline(rect.x_range(), rect.top() + 1.0, Stroke::new(2.0, accent()));
            }
        }
        if let Some(dragged) = response.dnd_release_payload::<Uuid>()
            && *dragged != uuid
        {
            let pointer_y = ui.input(|i| i.pointer.interact_pos()).map_or(cy, |p| p.y);
            let into = is_group && (pointer_y - rect.top()) > rect.height() * 0.3;
            let target = if into {
                Drop::Into(uuid)
            } else {
                Drop::Before { parent, index }
            };
            actions.push(Action::Move(*dragged, target));
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }

        if is_group && is_open {
            rows(app, ui, node.children(), Some(uuid), depth + 1, actions);
        }
    }
}

// Icons are drawn with shapes so they do not depend on font glyphs.

fn fold_arrow(painter: &egui::Painter, c: egui::Pos2, open: bool, color: Color32) {
    let pts = if open {
        vec![
            c + egui::vec2(-4.0, -2.0),
            c + egui::vec2(4.0, -2.0),
            c + egui::vec2(0.0, 3.0),
        ]
    } else {
        vec![
            c + egui::vec2(-2.0, -4.0),
            c + egui::vec2(3.0, 0.0),
            c + egui::vec2(-2.0, 4.0),
        ]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn type_icon(painter: &egui::Painter, c: egui::Pos2, kind: &str) {
    match kind {
        "group" => {
            let color = Color32::from_rgb(0xe8, 0xc0, 0x5a);
            let body =
                egui::Rect::from_center_size(c + egui::vec2(0.0, 1.0), egui::vec2(12.0, 8.0));
            let tab =
                egui::Rect::from_min_size(body.min - egui::vec2(0.0, 2.5), egui::vec2(5.0, 3.0));
            painter.rect_filled(tab, 1.0, color);
            painter.rect_filled(body, 1.5, color);
        }
        "cube" => {
            let color = Color32::from_rgb(0x8c, 0xb4, 0xff);
            let r = egui::Rect::from_center_size(c, egui::vec2(9.0, 9.0));
            painter.rect_filled(r, 1.5, color.gamma_multiply(0.35));
            painter.rect_stroke(r, 1.5, Stroke::new(1.5, color), egui::StrokeKind::Inside);
        }
        "mesh" => {
            let color = Color32::from_rgb(0xb5, 0x9c, 0xff);
            let pts = vec![
                c + egui::vec2(0.0, -5.0),
                c + egui::vec2(5.0, 0.0),
                c + egui::vec2(0.0, 5.0),
                c + egui::vec2(-5.0, 0.0),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        _ => {
            painter.circle_stroke(c, 4.0, Stroke::new(1.5, Color32::from_gray(170)));
            painter.circle_filled(c, 1.5, Color32::from_gray(170));
        }
    }
}

fn eye_icon(painter: &egui::Painter, c: egui::Pos2, visible: bool, color: Color32) {
    if visible {
        let pts: Vec<egui::Pos2> = (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0 * std::f32::consts::TAU;
                c + egui::vec2(6.0 * t.cos(), 3.5 * t.sin())
            })
            .collect();
        painter.add(egui::Shape::closed_line(pts, Stroke::new(1.2, color)));
        painter.circle_filled(c, 1.8, color);
    } else {
        painter.line_segment(
            [c - egui::vec2(5.0, 0.0), c + egui::vec2(5.0, 0.0)],
            Stroke::new(1.5, color),
        );
    }
}
