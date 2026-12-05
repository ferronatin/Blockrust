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

const ROW_HEIGHT: f32 = 30.0;
const INDENT: f32 = 20.0;

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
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
        if selected {
            painter.rect_filled(rect, 0.0, crate::theme::SELECTED);
        } else if response.hovered() {
            painter.rect_filled(rect, 0.0, crate::theme::ELEVATED);
        }

        let mut x = rect.left() + 4.0 + depth as f32 * INDENT;
        let cy = rect.center().y;
        let text_color = if !visible {
            crate::theme::SUBTLE
        } else if selected {
            crate::theme::LIGHT
        } else {
            crate::theme::TEXT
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
            crate::theme::paint_icon(
                &painter,
                arrow_rect.expand(3.0),
                if is_open {
                    "expand_more"
                } else {
                    "chevron_right"
                },
                19.0,
                crate::theme::SUBTLE,
            );
            if arrow.clicked() {
                actions.push(Action::ToggleOpen(uuid, !is_open));
            }
        }
        x += 14.0;

        let marker = match app.project.element(uuid) {
            Some(bb_core::Element::Cube(c)) => c.color,
            Some(bb_core::Element::Mesh(m)) => m.color,
            _ => app.project.group(uuid).map_or(0, |g| g.color),
        };
        let mc = bb_core::marker_color(marker);
        let icon_color = Color32::from_rgb(mc[0], mc[1], mc[2]);
        let icon = match kind {
            "group" => {
                if is_open {
                    "folder_open"
                } else {
                    "folder"
                }
            }
            "cube" => "fa-cube",
            "mesh" => "fa-gem",
            "locator" => "fa-anchor",
            "null_object" => "fa-circle",
            _ => "fiber_manual_record",
        };
        crate::theme::paint_icon(
            &painter,
            egui::Rect::from_center_size(egui::pos2(x + 8.0, cy), egui::vec2(20.0, 20.0)),
            icon,
            if kind == "group" { 20.0 } else { 19.0 },
            if kind == "group" {
                crate::theme::TEXT
            } else {
                icon_color
            },
        );
        x += 22.0;
        painter.text(
            egui::pos2(x, cy),
            egui::Align2::LEFT_CENTER,
            name,
            egui::FontId::proportional(15.5),
            text_color,
        );

        // Visibility toggle at the right edge.
        let eye_rect = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 14.0, cy),
            egui::vec2(18.0, 18.0),
        );
        let eye = ui.interact(eye_rect, ui.scope_id().with(("eye", uuid)), Sense::click());
        let eye_color = if eye.hovered() {
            crate::theme::LIGHT
        } else {
            crate::theme::TEXT
        };
        crate::theme::paint_icon(
            &painter,
            eye_rect.expand(2.0),
            if visible {
                "visibility"
            } else {
                "visibility_off"
            },
            19.0,
            eye_color,
        );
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
