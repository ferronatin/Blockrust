//! The 3D viewport: renders the scene with bb-render into a texture, shows it
//! as an image and handles camera navigation, picking and the move gizmo.

use bb_render::{SceneMesh, SceneOptions, Viewport};
use eframe::egui::{self, Color32, Rect, Sense, pos2};
use glam::Vec2;

use crate::app::{BlockrustApp, Mode};

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui, frame: &eframe::Frame) {
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let Some(rs) = frame.wgpu_render_state() else {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "wgpu is not available",
            egui::FontId::proportional(16.0),
            Color32::LIGHT_RED,
        );
        return;
    };

    app.anim.pose = if app.mode == Mode::Animate {
        crate::anim_panel::current_pose(app)
    } else {
        None
    };

    // --- tools first: they may claim the pointer ---
    let gizmo_owns_pointer = match app.mode {
        Mode::Paint => crate::paint::viewport_interact(app, ui, &response, rect),
        // Display mode previews the slot transform; elements are not edited.
        Mode::Display => false,
        _ => crate::gizmo::interact(app, ui, rect, &response),
    };

    // --- navigation (Blockbench: left drag rotates, right/middle drag pans) ---
    if !gizmo_owns_pointer {
        let delta = response.drag_delta();
        if response.dragged_by(egui::PointerButton::Primary) && !ui.input(|i| i.modifiers.shift) {
            app.camera.orbit(Vec2::new(delta.x, delta.y));
        } else if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
            || (response.dragged_by(egui::PointerButton::Primary)
                && ui.input(|i| i.modifiers.shift))
        {
            app.camera.pan(Vec2::new(delta.x, delta.y), rect.height());
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            app.camera.zoom(scroll / 50.0);
        }
    }

    // --- picking ---
    if response.clicked()
        && !gizmo_owns_pointer
        && app.mode != Mode::Paint
        && let Some(pos) = response.interact_pointer_pos()
    {
        let ndc = Vec2::new(
            (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0,
            1.0 - (pos.y - rect.min.y) / rect.height() * 2.0,
        );
        let (origin, dir) = app.camera.ray(ndc, rect.width() / rect.height().max(1.0));
        let additive = ui.input(|i| i.modifiers.command || i.modifiers.shift);
        let marker = helper_markers(app, rect)
            .into_iter()
            .filter(|(_, p, _)| p.distance(pos) < 9.0)
            .min_by(|a, b| a.1.distance(pos).total_cmp(&b.1.distance(pos)));
        if let Some((id, ..)) = marker.filter(|_| app.mesh_edit.is_none()) {
            app.select(id, additive);
        } else if app.mesh_edit.is_some() {
            mesh_edit_click(app, rect, pos, origin, dir, additive);
        } else if app.mode == Mode::Animate {
            // Animate mode selects bones: clicking a cube selects its group.
            let hit = bb_render::pick::pick_element_posed(
                &app.project,
                app.anim.pose.as_ref(),
                origin,
                dir,
            );
            match hit.map(|(id, _)| app.project.parent_of(id).unwrap_or(id)) {
                Some(id) => app.select(id, false),
                None => app.clear_selection(),
            }
        } else {
            match bb_render::pick::pick_element(&app.project, origin, dir) {
                Some((id, _)) => app.select(id, additive),
                None if !additive => app.clear_selection(),
                None => {}
            }
        }
    }

    // --- render ---
    let device = &rs.device;
    let queue = &rs.queue;
    let needs_scene = app.rendered_revision != Some(app.revision)
        || app.synced_textures_revision != Some(app.textures_revision);
    let options = needs_scene.then(|| SceneOptions {
        selected: app.selected_elements(),
        mesh_edit: app
            .mesh_edit
            .as_ref()
            .map(|e| bb_render::mesh::MeshEditOverlay {
                mesh: e.mesh,
                selected_vertices: e.vertices.clone(),
                selected_faces: e.faces.clone(),
                selected_edges: e.edges.clone(),
            }),
        show_grid: app.show_grid,
        solid: app.solid_view,
        pose: app.anim.pose.clone(),
        model_matrix: (app.mode == Mode::Display).then(|| display_matrix(app)),
    });
    let viewport = app.viewport.get_or_insert_with(|| {
        let mut v = Viewport::new(device, queue);
        // Blockbench's preview background (--color-dark with the checkerboard tone).
        let lin = |c: f64| {
            let c = c / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let _ = lin;
        v.background = [20.0 / 255.0, 23.0 / 255.0, 27.0 / 255.0, 1.0];
        v
    });
    if app.synced_textures_revision != Some(app.textures_revision) {
        let dir = app
            .path
            .as_ref()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()));
        viewport.sync_textures(device, queue, &app.project, dir.as_deref());
        app.synced_textures_revision = Some(app.textures_revision);
        app.rendered_revision = None;
    }
    for (uuid, image) in crate::paint::take_gpu_updates(app) {
        if let Some(vp) = app.viewport.as_mut() {
            vp.update_texture_image(device, queue, uuid, &image);
        }
    }
    let viewport = app.viewport.as_mut().expect("created above");
    if let Some(options) = options {
        let scene = SceneMesh::build(&app.project, &options, &|u| viewport.image_size(u));
        viewport.upload_scene(device, queue, &scene);
        app.rendered_revision = Some(app.revision);
    }
    let ppp = ui.ctx().pixels_per_point();
    let size = [
        (rect.width() * ppp).round() as u32,
        (rect.height() * ppp).round() as u32,
    ];
    viewport.render(device, queue, size, &app.camera);

    let Some(view) = viewport.output_view() else {
        return;
    };
    let generation = viewport.generation();
    let texture_id = {
        let mut renderer = rs.renderer.write();
        match app.viewport_texture {
            Some((id, current)) if current == generation => id,
            Some((id, _)) => {
                renderer.update_egui_texture_from_wgpu_texture(device, view, wgpu_filter(), id);
                app.viewport_texture = Some((id, generation));
                id
            }
            None => {
                let id = renderer.register_native_texture(device, view, wgpu_filter());
                app.viewport_texture = Some((id, generation));
                id
            }
        }
    };
    ui.painter().image(
        texture_id,
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    paint_vertices(app, ui, rect);
    paint_helpers(app, ui, rect);
    if matches!(app.mode, Mode::Edit | Mode::Animate) {
        crate::gizmo::paint(app, ui, rect);
    }

    overlay(app, ui, rect);
}

/// Blockbench's viewport overlay: the buttons in the top right corner and
/// the axis helper in the bottom right corner.
fn overlay(app: &mut BlockrustApp, ui: &mut egui::Ui, rect: Rect) {
    use crate::theme as t;
    let mut x = rect.right() - 8.0;
    for (icon, tip, action) in [
        ("menu", "Ângulos de câmera", 2),
        ("sort", "Alternar grade", 1),
        ("image", "Fotografar modelo", 0),
    ] {
        let b = Rect::from_min_size(
            egui::pos2(x - 32.0, rect.top() + 4.0),
            egui::vec2(32.0, 32.0),
        );
        let resp = ui.interact(b, ui.scope_id().with(("vp_btn", action)), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(b, 4.0, t::SELECTED);
        }
        t::paint_icon(
            ui.painter(),
            b,
            icon,
            22.0,
            if resp.hovered() { t::LIGHT } else { t::TEXT },
        );
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            match action {
                0 => app.screenshot(),
                1 => {
                    app.show_grid = !app.show_grid;
                    app.changed();
                }
                _ => {}
            }
        }
        if action == 2 {
            egui::Popup::menu(&resp).show(|ui| {
                for (label, yaw, pitch) in [
                    ("Frente", 180.0f32, 0.0f32),
                    ("Trás", 0.0, 0.0),
                    ("Esquerda", -90.0, 0.0),
                    ("Direita", 90.0, 0.0),
                    ("Topo", 180.0, 89.0),
                    ("Base", 180.0, -89.0),
                    ("Perspectiva", 225.0, 25.0),
                ] {
                    if ui.button(label).clicked() {
                        app.camera.yaw = yaw.to_radians();
                        app.camera.pitch = pitch.to_radians();
                        app.changed();
                    }
                }
                ui.separator();
                if ui.button("Centralizar o campo visual na seleção").clicked() {
                    app.frame_all();
                }
            });
        }
        x -= 34.0;
    }
    // Axis helper (X red, Y green, Z blue), like Blockbench's orbit gizmo.
    let center = egui::pos2(rect.right() - 42.0, rect.bottom() - 52.0);
    let view = app.camera.view();
    let mut axes = [
        (glam::Vec3::X, t::AXIS_X, "X"),
        (glam::Vec3::Y, t::AXIS_Y, "Y"),
        (glam::Vec3::Z, t::AXIS_Z, "Z"),
        (-glam::Vec3::X, t::AXIS_X.gamma_multiply(0.6), ""),
        (-glam::Vec3::Y, t::AXIS_Y.gamma_multiply(0.6), ""),
        (-glam::Vec3::Z, t::AXIS_Z.gamma_multiply(0.6), ""),
    ];
    // Draw the far ones first.
    axes.sort_by(|a, b| {
        view.transform_vector3(a.0)
            .z
            .total_cmp(&view.transform_vector3(b.0).z)
    });
    for (dir, color, label) in axes {
        let v = view.transform_vector3(dir);
        let p = center + egui::vec2(v.x, -v.y) * 22.0;
        if !label.is_empty() {
            ui.painter()
                .line_segment([center, p], egui::Stroke::new(2.0, color));
            ui.painter().circle_filled(p, 9.0, color);
            ui.painter().text(
                p,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(11.0),
                Color32::from_rgb(0x10, 0x13, 0x16),
            );
        } else {
            ui.painter().circle_filled(p, 9.0, color);
        }
    }
}

/// Screen positions of the edited mesh's vertices.
fn vertex_screen_positions(app: &BlockrustApp, rect: Rect) -> Vec<(String, egui::Pos2)> {
    let Some(edit) = &app.mesh_edit else {
        return Vec::new();
    };
    let Some(mesh) = app.project.element(edit.mesh).and_then(|e| e.as_mesh()) else {
        return Vec::new();
    };
    let m = bb_core::transform::TransformCache::new(&app.project).mesh_matrix(mesh);
    mesh.vertices
        .iter()
        .filter_map(|(k, p)| {
            let w = m.transform_point3(glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
            crate::gizmo::project_point(app, rect, w).map(|s| (k.clone(), s))
        })
        .collect()
}

/// In mesh edit mode a click selects the nearest vertex within 8 px, else
/// the face under the mouse.
fn mesh_edit_click(
    app: &mut BlockrustApp,
    rect: Rect,
    pos: egui::Pos2,
    origin: glam::Vec3,
    dir: glam::Vec3,
    additive: bool,
) {
    let nearest = vertex_screen_positions(app, rect)
        .into_iter()
        .map(|(k, s)| (k, s.distance(pos)))
        .filter(|(_, d)| *d < 8.0)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((key, _)) = nearest {
        app.select_vertex(key, additive);
        return;
    }
    // Then the nearest edge within 6 px.
    let screen: std::collections::HashMap<String, egui::Pos2> =
        vertex_screen_positions(app, rect).into_iter().collect();
    let edge = app
        .mesh_edit
        .as_ref()
        .and_then(|e| app.project.element(e.mesh))
        .and_then(|e| e.as_mesh())
        .map(|m| m.edges())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(a, b)| {
            let (pa, pb) = (screen.get(&a)?, screen.get(&b)?);
            let ab = *pb - *pa;
            let t = ((pos - *pa).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            let d = (*pa + ab * t).distance(pos);
            (d < 6.0).then_some((a, b, d))
        })
        .min_by(|x, y| x.2.total_cmp(&y.2));
    if let Some((a, b, _)) = edge {
        app.select_edge(a, b, additive);
        return;
    }
    let Some(edit) = &app.mesh_edit else { return };
    let face = app
        .project
        .element(edit.mesh)
        .and_then(|e| e.as_mesh())
        .and_then(|m| bb_render::pick::pick_mesh_face(&app.project, m, origin, dir));
    match face {
        Some((key, _)) => app.select_face(key, additive),
        None if !additive => {
            if let Some(e) = &mut app.mesh_edit {
                e.vertices.clear();
                e.faces.clear();
                e.edges.clear();
            }
            app.changed();
        }
        None => {}
    }
}

fn paint_vertices(app: &BlockrustApp, ui: &egui::Ui, rect: Rect) {
    let Some(edit) = &app.mesh_edit else { return };
    let painter = ui.painter_at(rect);
    for (key, pos) in vertex_screen_positions(app, rect) {
        let selected = edit.vertices.contains(&key);
        let (r, color) = if selected {
            (4.0, Color32::from_rgb(0xff, 0x9e, 0x33))
        } else {
            (3.0, Color32::from_gray(235))
        };
        painter.circle(
            pos,
            r,
            color,
            egui::Stroke::new(1.0, Color32::from_gray(20)),
        );
    }
}

fn wgpu_filter() -> eframe::wgpu::FilterMode {
    eframe::wgpu::FilterMode::Linear
}

/// Null objects and locators: (uuid, screen position, IK target position).
fn helper_markers(
    app: &BlockrustApp,
    rect: Rect,
) -> Vec<(bb_core::Uuid, egui::Pos2, Option<egui::Pos2>)> {
    let cache = bb_core::transform::TransformCache::with_pose(&app.project, app.anim.pose.as_ref());
    let anim = crate::anim_panel::current_animation(app).filter(|_| app.mode == Mode::Animate);
    let mut sampler = bb_anim::Sampler::default();
    let mut out = Vec::new();
    for e in &app.project.elements {
        let bb_core::Element::Other(o) = e else {
            continue;
        };
        if !(o.kind == "null_object" || o.kind == "locator") || !cache.parents_visible(o.uuid) {
            continue;
        }
        let mut p = o.position();
        if let Some(a) = anim.and_then(|a| a.animator(o.uuid)) {
            let kfs: Vec<_> = a.channel("position").collect();
            if let Some(off) = sampler.channel(&kfs, app.anim.time) {
                for i in 0..3 {
                    p[i] += off[i];
                }
            }
        }
        let world = cache.point(o.uuid, p);
        let Some(screen) = crate::gizmo::project_point(app, rect, world) else {
            continue;
        };
        let target = o
            .str_field("ik_target")
            .parse::<bb_core::Uuid>()
            .ok()
            .and_then(|t| {
                if app.project.group(t).is_some() {
                    Some(cache.group_matrix(t).transform_point3(glam::Vec3::ZERO))
                } else {
                    match app.project.element(t) {
                        Some(bb_core::Element::Other(x)) => Some(cache.point(t, x.position())),
                        _ => None,
                    }
                }
            })
            .and_then(|w| crate::gizmo::project_point(app, rect, w));
        out.push((o.uuid, screen, target));
    }
    out
}

fn paint_helpers(app: &BlockrustApp, ui: &egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    for (id, p, target) in helper_markers(app, rect) {
        let selected = app.selection.contains(&id);
        let null = crate::anim_panel::is_null_object(app, id);
        let color = if selected {
            Color32::from_rgb(0xff, 0xd0, 0x40)
        } else if null {
            Color32::from_rgb(0xe0, 0x9c, 0xff)
        } else {
            Color32::from_rgb(0x9c, 0xd8, 0xff)
        };
        if let Some(t) = target {
            painter.add(egui::Shape::dashed_line(
                &[p, t],
                egui::Stroke::new(1.0, color.gamma_multiply(0.7)),
                4.0,
                3.0,
            ));
        }
        let r = 6.0;
        painter.circle_stroke(p, r, egui::Stroke::new(1.5, color));
        painter.line_segment(
            [p - egui::vec2(r + 3.0, 0.0), p + egui::vec2(r + 3.0, 0.0)],
            egui::Stroke::new(1.0, color),
        );
        painter.line_segment(
            [p - egui::vec2(0.0, r + 3.0), p + egui::vec2(0.0, r + 3.0)],
            egui::Stroke::new(1.0, color),
        );
    }
}

/// Display mode preview: the slot's rotation, translation and scale applied
/// around the block center, like Blockbench's display preview.
fn display_matrix(app: &BlockrustApp) -> glam::Mat4 {
    let [r, tr, sc] = app.display_transform(&app.display_slot);
    let center = glam::Vec3::splat(8.0);
    let rot = bb_core::transform::rotation_quat(r);
    glam::Mat4::from_translation(center + glam::Vec3::new(tr[0] as f32, tr[1] as f32, tr[2] as f32))
        * glam::Mat4::from_scale_rotation_translation(
            glam::Vec3::new(sc[0] as f32, sc[1] as f32, sc[2] as f32),
            rot,
            glam::Vec3::ZERO,
        )
        * glam::Mat4::from_translation(-center)
}
