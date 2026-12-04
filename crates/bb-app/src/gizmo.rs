//! Move gizmo: three axis arrows at the selection centre. Dragging an arrow
//! moves the selected cubes (and groups) along that axis, snapped to the grid
//! like Blockbench (1 unit, Shift = 0.25, Ctrl = free).

use std::collections::HashMap;

use bb_core::{Uuid, Vec3d};
use bb_history::Aspects;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use glam::{Mat4, Vec3};

use crate::app::BlockrustApp;

const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(0xf5, 0x3d, 0x4f), // X red
    Color32::from_rgb(0x4c, 0xd9, 0x5d), // Y green
    Color32::from_rgb(0x3d, 0x8b, 0xf5), // Z blue
];
const HANDLE_PX: f32 = 90.0;

#[derive(Default)]
pub struct GizmoState {
    hovered: Option<usize>,
    drag: Option<Drag>,
}

struct Drag {
    axis: usize,
    start_mouse: Pos2,
    /// Screen direction of the axis and world units per pixel along it.
    screen_dir: egui::Vec2,
    units_per_px: f32,
    cubes: HashMap<Uuid, (Vec3d, Vec3d, Vec3d)>,
    groups: HashMap<Uuid, Vec3d>,
    applied: f64,
}

impl GizmoState {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// World-space bounds of the selection.
pub fn selection_bounds(app: &BlockrustApp) -> Option<([f32; 3], [f32; 3])> {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    let transforms = bb_core::transform::TransformCache::new(&app.project);
    for id in app.selected_elements() {
        let Some(cube) = app.project.element(id).and_then(|e| e.as_cube()) else {
            continue;
        };
        let m = transforms.cube_matrix(cube);
        for c in bb_core::transform::cube_corners(cube) {
            let w = m.transform_point3(c);
            min = min.min(w);
            max = max.max(w);
            any = true;
        }
    }
    if !any {
        // A selected empty group: use its pivot.
        for g in &app.selection {
            if let Some(group) = app.project.group(*g) {
                let p = Vec3::new(
                    group.origin[0] as f32,
                    group.origin[1] as f32,
                    group.origin[2] as f32,
                );
                return Some((p.into(), p.into()));
            }
        }
    }
    any.then_some((min.into(), max.into()))
}

fn to_screen(view_proj: &Mat4, rect: Rect, p: Vec3) -> Option<Pos2> {
    let clip = *view_proj * p.extend(1.0);
    if clip.w <= 0.0 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    Some(Pos2::new(
        rect.min.x + (ndc.x + 1.0) * 0.5 * rect.width(),
        rect.min.y + (1.0 - ndc.y) * 0.5 * rect.height(),
    ))
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + ab * t).distance(p)
}

struct Geometry {
    center: Pos2,
    ends: [Option<Pos2>; 3],
    len: f32,
}

fn geometry(app: &BlockrustApp, rect: Rect) -> Option<Geometry> {
    let (min, max) = selection_bounds(app)?;
    let center = (Vec3::from(min) + Vec3::from(max)) * 0.5;
    let aspect = rect.width() / rect.height().max(1.0);
    let view_proj = app.camera.view_proj(aspect);
    let c_screen = to_screen(&view_proj, rect, center)?;
    // Arrow length in world units so that it is about HANDLE_PX on screen.
    let dist = (app.camera.eye() - center).length();
    let world_per_px =
        2.0 * dist * (app.camera.fov.to_radians() / 2.0).tan() / rect.height().max(1.0);
    let len = HANDLE_PX * world_per_px;
    let mut ends = [None; 3];
    for (axis, end) in ends.iter_mut().enumerate() {
        *end = to_screen(&view_proj, rect, center + Vec3::AXES[axis] * len);
    }
    Some(Geometry {
        center: c_screen,
        ends,
        len,
    })
}

/// Handles hovering and dragging. Returns `true` while the gizmo owns the
/// pointer, so the viewport does not orbit at the same time.
pub fn interact(
    app: &mut BlockrustApp,
    ui: &egui::Ui,
    rect: Rect,
    response: &egui::Response,
) -> bool {
    let Some(Geometry {
        center: c_screen,
        ends,
        len,
    }) = geometry(app, rect)
    else {
        app.gizmo = GizmoState::default();
        return false;
    };

    let pointer = ui.input(|i| i.pointer.hover_pos());
    if app.gizmo.drag.is_none() {
        app.gizmo.hovered = pointer.filter(|p| rect.contains(*p)).and_then(|p| {
            (0..3)
                .filter_map(|a| ends[a].map(|e| (a, distance_to_segment(p, c_screen, e))))
                .filter(|(_, d)| *d < 9.0)
                .min_by(|x, y| x.1.total_cmp(&y.1))
                .map(|(a, _)| a)
        });
    }

    // Start dragging.
    if response.drag_started_by(egui::PointerButton::Primary)
        && let Some(axis) = app.gizmo.hovered
        && let Some(end) = ends[axis]
    {
        let screen = end - c_screen;
        let px = screen.length().max(1.0);
        let mut cubes = HashMap::new();
        let elements = app.selected_elements();
        for id in &elements {
            if let Some(c) = app.project.element(*id).and_then(|e| e.as_cube()) {
                cubes.insert(*id, (c.from, c.to, c.origin));
            }
        }
        let groups_list = app.selected_groups_deep();
        let groups = groups_list
            .iter()
            .filter_map(|g| app.project.group(*g).map(|gr| (*g, gr.origin)))
            .collect();
        // Groups are recorded too so their pivots move with the cubes.
        app.begin_edit(
            "Move",
            Aspects {
                elements,
                groups: groups_list,
                ..Default::default()
            },
        );
        app.gizmo.drag = Some(Drag {
            axis,
            start_mouse: response.interact_pointer_pos().unwrap_or(c_screen),
            screen_dir: screen / px,
            units_per_px: len / px,
            cubes,
            groups,
            applied: 0.0,
        });
    }

    // Update the drag.
    let mut owns_pointer = app.gizmo.hovered.is_some();
    if let Some(drag) = &mut app.gizmo.drag {
        owns_pointer = true;
        if let Some(p) = response.interact_pointer_pos().or(pointer) {
            let along = (p - drag.start_mouse).dot(drag.screen_dir) * drag.units_per_px;
            let mods = ui.input(|i| i.modifiers);
            let snap = if mods.command {
                0.0
            } else if mods.shift {
                0.25
            } else {
                1.0
            };
            let amount = if snap > 0.0 {
                (along as f64 / snap).round() * snap
            } else {
                along as f64
            };
            if amount != drag.applied {
                drag.applied = amount;
                let axis = drag.axis;
                for (id, (from, to, origin)) in &drag.cubes {
                    if let Some(c) = app.project.element_mut(*id).and_then(|e| e.as_cube_mut()) {
                        c.from = *from;
                        c.to = *to;
                        c.origin = *origin;
                        c.from[axis] += amount;
                        c.to[axis] += amount;
                        c.origin[axis] += amount;
                    }
                }
                for (id, origin) in &drag.groups {
                    if let Some(g) = app.project.group_mut(*id) {
                        g.origin = *origin;
                        g.origin[axis] += amount;
                    }
                }
                app.revision += 1;
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            let moved = drag.applied;
            app.gizmo.drag = None;
            let label = std::mem::take(&mut app.edit_label);
            app.history.finish(&app.project, label, &Aspects::default());
            app.set_status(format!("Moved {moved} units"));
        }
    }
    owns_pointer
}

/// Paints the arrows (call after the viewport image so they stay on top).
pub fn paint(app: &BlockrustApp, ui: &egui::Ui, rect: Rect) {
    let Some(Geometry { center, ends, .. }) = geometry(app, rect) else {
        return;
    };
    let painter = ui.painter_at(rect);
    for axis in 0..3 {
        let Some(end) = ends[axis] else { continue };
        let active = app.gizmo.hovered == Some(axis)
            || app.gizmo.drag.as_ref().is_some_and(|d| d.axis == axis);
        let color = if active {
            Color32::WHITE
        } else {
            AXIS_COLORS[axis]
        };
        let width = if active { 3.5 } else { 2.5 };
        painter.line_segment([center, end], Stroke::new(width, color));
        let dir = (end - center).normalized();
        let side = egui::vec2(-dir.y, dir.x);
        let tip = end + dir * 10.0;
        painter.add(egui::Shape::convex_polygon(
            vec![tip, end + side * 5.0, end - side * 5.0],
            color,
            Stroke::NONE,
        ));
    }
    painter.circle_filled(center, 3.5, Color32::from_gray(230));
}
