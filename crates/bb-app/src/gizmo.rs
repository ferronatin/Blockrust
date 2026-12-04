//! Transform gizmo: three axis handles at the selection centre.
//!
//! * **Move** (V): moves cubes, meshes and groups, or the selected vertices
//!   in mesh edit mode. Snaps to 1 unit (Shift = 0.25, Ctrl = free).
//! * **Resize** (S): grows cubes along the positive axis; scales meshes or
//!   selected vertices along the axis.
//! * **Rotate** (R): changes the rotation around the axis, in 22.5° steps for
//!   Java blocks and 5° elsewhere (Shift = 1°, Ctrl = free).
//!
//! A drag keeps copies of the original elements and re-applies the total
//! amount each frame, so snapping never accumulates rounding errors.

use bb_core::element::Element;
use bb_core::transform::TransformCache;
use bb_core::{Group, Uuid, Vec3d};
use bb_history::Aspects;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use glam::{DVec3, Mat4, Vec3};

use crate::app::BlockrustApp;

const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(0xf5, 0x3d, 0x4f), // X red
    Color32::from_rgb(0x4c, 0xd9, 0x5d), // Y green
    Color32::from_rgb(0x3d, 0x8b, 0xf5), // Z blue
];
const HANDLE_PX: f32 = 90.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Move,
    Resize,
    Rotate,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Move => "Move (V)",
            Tool::Resize => "Resize (S)",
            Tool::Rotate => "Rotate (R)",
        }
    }
}

#[derive(Default)]
pub struct GizmoState {
    pub tool: Tool,
    hovered: Option<usize>,
    drag: Option<Drag>,
}

struct Drag {
    axis: usize,
    start_mouse: Pos2,
    /// Screen direction of the axis and world units per pixel along it.
    screen_dir: egui::Vec2,
    units_per_px: f32,
    elements: Vec<Element>,
    groups: Vec<Group>,
    /// Mesh edit mode: the vertices being transformed.
    vertices: Option<(Uuid, Vec<String>)>,
    /// Animate mode: bone, keyframe channel and its value when the drag began.
    anim: Option<(Uuid, &'static str, Vec3d)>,
    applied: f64,
}

impl GizmoState {
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Forgets hover and drag state, keeping the tool.
    pub fn cancel(&mut self) {
        self.hovered = None;
        self.drag = None;
    }
}

fn v3(p: Vec3d) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)
}

/// World-space bounds of the selection (or of the selected vertices in mesh
/// edit mode).
pub fn selection_bounds(app: &BlockrustApp) -> Option<([f32; 3], [f32; 3])> {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    let mut any = false;
    let mut add = |w: Vec3| {
        min = min.min(w);
        max = max.max(w);
        any = true;
    };
    if app.mode == crate::app::Mode::Animate {
        let bone = crate::anim_panel::selected_bone(app)?;
        let transforms = TransformCache::with_pose(&app.project, app.anim.pose.as_ref());
        let p = match app.project.element(bone) {
            Some(Element::Other(o)) => {
                let offset = crate::anim_panel::current_animation(app)
                    .and_then(|a| a.animator(bone))
                    .and_then(|an| {
                        let kfs: Vec<_> = an.channel("position").collect();
                        bb_anim::Sampler::default().channel(&kfs, app.anim.time)
                    })
                    .unwrap_or([0.0; 3]);
                let r = o.position();
                transforms.point(bone, [r[0] + offset[0], r[1] + offset[1], r[2] + offset[2]])
            }
            _ => transforms.group_matrix(bone).transform_point3(Vec3::ZERO),
        };
        return Some((p.into(), p.into()));
    }
    let transforms = TransformCache::new(&app.project);
    if let Some(edit) = &app.mesh_edit {
        let mesh = app.project.element(edit.mesh).and_then(Element::as_mesh)?;
        let m = transforms.mesh_matrix(mesh);
        for k in &edit.vertices {
            if let Some(p) = mesh.vertex(k) {
                add(m.transform_point3(p.as_vec3()));
            }
        }
        return any.then_some((min.into(), max.into()));
    }
    for id in app.selected_elements() {
        match app.project.element(id) {
            Some(Element::Cube(cube)) => {
                let m = transforms.cube_matrix(cube);
                for c in bb_core::transform::cube_corners(cube) {
                    add(m.transform_point3(c));
                }
            }
            Some(Element::Mesh(mesh)) => {
                let m = transforms.mesh_matrix(mesh);
                for (_, p) in &mesh.vertices {
                    add(m.transform_point3(v3(*p)));
                }
            }
            Some(Element::Other(o)) if o.data.contains_key("position") => {
                add(transforms.point(id, o.position()));
            }
            _ => {}
        }
    }
    if !any {
        // A selected empty group: use its pivot.
        for g in &app.selection {
            if let Some(group) = app.project.group(*g) {
                let p = v3(group.origin);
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

/// Projects a world point to screen coordinates of the viewport.
pub fn project_point(app: &BlockrustApp, rect: Rect, p: Vec3) -> Option<Pos2> {
    let aspect = rect.width() / rect.height().max(1.0);
    to_screen(&app.camera.view_proj(aspect), rect, p)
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
    // Handle length in world units so that it is about HANDLE_PX on screen.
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

fn snap_step(app: &BlockrustApp, tool: Tool, mods: egui::Modifiers) -> f64 {
    if mods.command {
        return 0.0;
    }
    match tool {
        Tool::Rotate if mods.shift => 1.0,
        Tool::Rotate if app.project.rotates_cubes_like_java() => 22.5,
        Tool::Rotate => 5.0,
        _ if mods.shift => 0.25,
        _ => 1.0,
    }
}

/// Java block cubes rotate on one axis, between -45° and 45°.
#[allow(clippy::needless_range_loop)] // the three axes read better as indices
fn java_rotation(mut rot: Vec3d, axis: usize) -> Vec3d {
    for i in 0..3 {
        if i != axis {
            rot[i] = 0.0;
        }
    }
    rot[axis] = rot[axis].clamp(-45.0, 45.0);
    rot
}

/// Scales `points` along `axis` so their extent grows by `amount`, keeping
/// the minimum fixed.
fn scale_along(points: &mut [(String, Vec3d)], keys: Option<&[String]>, axis: usize, amount: f64) {
    let chosen = |k: &String| keys.is_none_or(|ks| ks.contains(k));
    let values: Vec<f64> = points
        .iter()
        .filter(|(k, _)| chosen(k))
        .map(|(_, p)| p[axis])
        .collect();
    let (Some(lo), Some(hi)) = (
        values.iter().copied().reduce(f64::min),
        values.iter().copied().reduce(f64::max),
    ) else {
        return;
    };
    let extent = hi - lo;
    if extent <= 1e-9 {
        return;
    }
    let factor = ((extent + amount) / extent).max(0.0);
    for (k, p) in points.iter_mut() {
        if chosen(k) {
            p[axis] = lo + (p[axis] - lo) * factor;
        }
    }
}

#[allow(clippy::needless_range_loop)] // the three axes read better as indices
fn apply(app: &mut BlockrustApp, drag: &Drag, amount: f64) {
    let axis = drag.axis;
    let tool = app.gizmo.tool;
    if let Some((bone, channel, start)) = drag.anim {
        let mut value = start;
        value[axis] += if channel == "scale" {
            amount * 0.1
        } else {
            amount
        };
        crate::anim_panel::set_gizmo_keyframe(app, bone, channel, value);
        return;
    }
    let java = app.project.rotates_cubes_like_java();
    let mut delta = [0.0; 3];
    delta[axis] = amount;

    if let Some((mesh_id, keys)) = &drag.vertices {
        let Some(Element::Mesh(orig)) = drag.elements.first() else {
            return;
        };
        // World axis -> mesh local space.
        let transforms = TransformCache::new(&app.project);
        let inv = transforms.mesh_matrix(orig).inverse();
        let local = inv.transform_vector3(Vec3::from(delta.map(|v| v as f32)));
        let local_axis = (0..3)
            .max_by(|a, b| local[*a].abs().total_cmp(&local[*b].abs()))
            .unwrap_or(axis);
        let mut mesh = orig.clone();
        match tool {
            Tool::Move => {
                mesh.translate_vertices(keys, [local.x as f64, local.y as f64, local.z as f64])
            }
            Tool::Resize => scale_along(&mut mesh.vertices, Some(keys), local_axis, amount),
            Tool::Rotate => {
                let center = mesh
                    .center_of(keys.iter().map(String::as_str))
                    .unwrap_or_default();
                let mut r = [0.0; 3];
                r[local_axis] = amount;
                let q = bb_core::transform::rotation_quat(r).as_dquat();
                for (k, p) in mesh.vertices.iter_mut() {
                    if keys.contains(k) {
                        *p = (center + q * (DVec3::from_array(*p) - center)).to_array();
                    }
                }
            }
        }
        if let Some(target) = app.project.element_mut(*mesh_id) {
            *target = Element::Mesh(mesh);
        }
        app.revision += 1;
        return;
    }

    for orig in &drag.elements {
        let mut e = orig.clone();
        match (&mut e, tool) {
            (Element::Cube(c), Tool::Move) => {
                for i in 0..3 {
                    c.from[i] += delta[i];
                    c.to[i] += delta[i];
                    c.origin[i] += delta[i];
                }
            }
            (Element::Cube(c), Tool::Resize) => {
                c.to[axis] = (c.to[axis] + amount).max(c.from[axis]);
                c.apply_box_uv();
            }
            (Element::Cube(c), Tool::Rotate) => {
                c.rotation[axis] += amount;
                if java {
                    c.rotation = java_rotation(c.rotation, axis);
                }
            }
            (Element::Mesh(m), Tool::Move) => {
                for i in 0..3 {
                    m.origin[i] += delta[i];
                }
            }
            (Element::Mesh(m), Tool::Resize) => scale_along(&mut m.vertices, None, axis, amount),
            (Element::Mesh(m), Tool::Rotate) => m.rotation[axis] += amount,
            (Element::Other(o), Tool::Move) if o.data.contains_key("position") => {
                let mut p = o.position();
                for i in 0..3 {
                    p[i] += delta[i];
                }
                o.set_position(p);
            }
            _ => {}
        }
        let id = e.uuid();
        if let Some(target) = app.project.element_mut(id) {
            *target = e;
        }
    }
    for orig in &drag.groups {
        let mut g = orig.clone();
        match tool {
            Tool::Move => g.origin[axis] += amount,
            Tool::Rotate => g.rotation[axis] += amount,
            Tool::Resize => {}
        }
        if let Some(target) = app.project.group_mut(g.uuid) {
            *target = g;
        }
    }
    app.revision += 1;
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
        app.gizmo.hovered = None;
        app.gizmo.drag = None;
        return false;
    };

    // Drags are recognised a few pixels after the press: hit-test the press point.
    let pointer = if response.drag_started() {
        ui.input(|i| i.pointer.press_origin())
    } else {
        ui.input(|i| i.pointer.hover_pos())
    };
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
        let label = match app.gizmo.tool {
            Tool::Move => "Move",
            Tool::Resize => "Resize",
            Tool::Rotate => "Rotate",
        };
        let anim = if app.mode == crate::app::Mode::Animate {
            let channel: &'static str = match app.gizmo.tool {
                Tool::Rotate => "rotation",
                Tool::Move => "position",
                Tool::Resize => "scale",
            };
            crate::anim_panel::selected_bone(app).and_then(|bone| {
                crate::anim_panel::begin_gizmo_keyframe(app, bone, channel)
                    .map(|start| (bone, channel, start))
            })
        } else {
            None
        };
        let (elements, groups, vertices) = match &app.mesh_edit {
            Some(edit) => (
                app.project
                    .element(edit.mesh)
                    .cloned()
                    .into_iter()
                    .collect::<Vec<_>>(),
                Vec::new(),
                Some((edit.mesh, edit.vertices.clone())),
            ),
            None => {
                let ids = app.selected_elements();
                let groups = app.selected_groups_deep();
                (
                    ids.iter()
                        .filter_map(|u| app.project.element(*u).cloned())
                        .collect(),
                    groups
                        .iter()
                        .filter_map(|g| app.project.group(*g).cloned())
                        .collect(),
                    None,
                )
            }
        };
        if anim.is_none() {
            app.begin_edit(
                label,
                Aspects {
                    elements: elements.iter().map(Element::uuid).collect(),
                    groups: groups.iter().map(|g: &Group| g.uuid).collect(),
                    ..Default::default()
                },
            );
        }
        // Rotating by dragging: 0.6° per pixel feels like Blockbench.
        let units_per_px = if app.gizmo.tool == Tool::Rotate {
            0.6
        } else {
            len / px
        };
        app.gizmo.drag = Some(Drag {
            axis,
            start_mouse: pointer.unwrap_or(c_screen),
            screen_dir: screen / px,
            units_per_px,
            elements,
            groups,
            vertices,
            anim,
            applied: 0.0,
        });
    }

    // Update the drag.
    let mut owns_pointer = app.gizmo.hovered.is_some();
    if let Some(drag) = app.gizmo.drag.take() {
        owns_pointer = true;
        let mut drag = drag;
        if let Some(p) = response.interact_pointer_pos().or(pointer) {
            let along = (p - drag.start_mouse).dot(drag.screen_dir) * drag.units_per_px;
            let step = snap_step(app, app.gizmo.tool, ui.input(|i| i.modifiers));
            let amount = if step > 0.0 {
                (along as f64 / step).round() * step
            } else {
                along as f64
            };
            if amount != drag.applied {
                drag.applied = amount;
                apply(app, &drag, amount);
            }
        }
        if ui.input(|i| i.pointer.primary_down()) {
            app.gizmo.drag = Some(drag);
        } else {
            let label = std::mem::take(&mut app.edit_label);
            app.history.finish(&app.project, label, &Aspects::default());
            let unit = if app.gizmo.tool == Tool::Rotate {
                "°"
            } else {
                " units"
            };
            app.set_status(format!(
                "{}: {}{unit}",
                app.gizmo.tool.label(),
                drag.applied
            ));
        }
    }
    owns_pointer
}

/// Paints the handles (call after the viewport image so they stay on top).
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
        match app.gizmo.tool {
            Tool::Move => {
                let tip = end + dir * 10.0;
                painter.add(egui::Shape::convex_polygon(
                    vec![tip, end + side * 5.0, end - side * 5.0],
                    color,
                    Stroke::NONE,
                ));
            }
            Tool::Resize => {
                let r = Rect::from_center_size(end + dir * 4.0, egui::vec2(9.0, 9.0));
                painter.rect_filled(r, 1.0, color);
            }
            Tool::Rotate => {
                painter.circle_stroke(end + dir * 6.0, 6.0, Stroke::new(2.0, color));
            }
        }
    }
    painter.circle_filled(center, 3.5, Color32::from_gray(230));
}
