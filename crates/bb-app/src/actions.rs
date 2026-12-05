//! Blockbench action ids (`BarItems`) wired to Blockrust. Menus and toolbars
//! come from Blockbench's own structure; this decides which entries work,
//! which are checked, and runs them. Entries without an implementation are
//! shown disabled, so the interface matches Blockbench without pretending.

use bb_core::element::Element;
use bb_history::Aspects;
use eframe::egui;

use crate::app::{BlockrustApp, Mode, PendingAction, Primitive};
use crate::gizmo::Tool;
use crate::paint::PaintTool;

/// Formats Blockrust can create (Blockbench ids).
pub const CREATABLE_FORMATS: &[&str] = &[
    "free",
    "java_block",
    "bedrock",
    "bedrock_block",
    "modded_entity",
];

fn has_selection(app: &BlockrustApp) -> bool {
    !app.selection.is_empty()
}

fn in_project(app: &BlockrustApp) -> bool {
    app.on_project_tab()
}

/// Whether an action is implemented and applicable right now.
pub fn enabled(app: &BlockrustApp, id: &str) -> bool {
    let project = in_project(app);
    match id {
        // Files
        "open_model"
        | "new"
        | "about_window"
        | "quickstart"
        | "wiki"
        | "discord"
        | "report_issue"
        | "plugin_documentation"
        | "plugins_window"
        | "ai_assistant"
        | "reload_plugins"
        | "toggle_sidebars"
        | "reset_layout" => true,
        f if CREATABLE_FORMATS.contains(&f) => true,
        "save_project" | "save_project_as" | "export_over" | "close_project" | "import"
        | "export" | "import_project" => project,
        "export_bedrock" => project && app.project.elements.iter().all(|e| e.as_mesh().is_none()),
        "export_blockmodel" => project,
        "export_obj" | "export_gltf" | "screenshot_model" | "screenshot" => project,
        "export_animation_file" | "save_all_animations" => {
            project && !app.project.animations.is_empty()
        }
        "load_animation_file" => project,
        // Edit
        "undo" => project && app.history.can_undo(),
        "redo" => project && app.history.can_redo(),
        "add_element" | "add_group" | "select_all" => project,
        "add_cube" | "add_mesh" | "add_mesh_cube" | "add_mesh_plane" | "add_mesh_cylinder"
        | "add_mesh_sphere" | "add_mesh_cone" => project,
        "add_null_object" => project && app.project.is_bone_rig(),
        "duplicate" | "delete" | "unselect_all" | "invert_selection" => {
            project && has_selection(app)
        }
        "rename" => project && app.selection.len() == 1,
        "unlock_everything" => project,
        // Transform
        "rotate" | "flip" | "center" | "properties" => project && has_selection(app),
        "flip_x" | "flip_y" | "flip_z" | "center_x" | "center_y" | "center_z"
        | "center_lateral" | "rotate_x_cw" | "rotate_x_ccw" | "rotate_y_cw" | "rotate_y_ccw"
        | "rotate_z_cw" | "rotate_z_ccw" | "flip_in_place_x" | "flip_in_place_y"
        | "flip_in_place_z" => project && !app.selected_elements().is_empty(),
        "toggle_visibility" | "toggle_locked" | "toggle_export" | "toggle_autouv"
        | "toggle_mirror_uv" => project && !app.selected_elements().is_empty(),
        // Tools
        "main_tools" | "swap_tools" => project,
        "move_tool" | "resize_tool" | "rotate_tool" => project,
        "knife_tool" => project && app.mesh_edit.is_some(),
        "brush_tool" | "eraser" | "fill_tool" | "color_picker" | "selection_tool" => project,
        // View
        "panels" | "outliner" | "transform" | "element" | "textures" | "uv" => project,
        "toggle_all_grids" | "toggle_ground_plane" | "toggle_shading" | "focus_on_selection" => {
            project
        }
        "view_mode" => project,
        // Mesh
        "convert_to_mesh" => false,
        "extrude_mesh_selection" | "loop_cut" => project && app.mesh_edit.is_some(),
        // Animation
        "add_animation"
        | "add_keyframe"
        | "play_animation"
        | "jump_to_timeline_start"
        | "jump_to_timeline_end"
        | "timeline_graph_editor"
        | "add_animation_controller"
        | "looped_animation_playback"
        | "select_effect_animator" => project,
        // Textures
        "import_texture" | "create_texture" => project,
        // UV
        "uv_mirror_x" | "uv_mirror_y" | "uv_maximize" | "uv_transparent" => {
            project && has_selection(app)
        }
        _ => false,
    }
}

/// Toggle state for checkable entries (`None` = not a toggle).
pub fn checked(app: &BlockrustApp, id: &str) -> Option<bool> {
    Some(match id {
        "move_tool" => app.mode != Mode::Paint && app.gizmo.tool == Tool::Move,
        "resize_tool" => app.mode != Mode::Paint && app.gizmo.tool == Tool::Resize,
        "rotate_tool" => app.mode != Mode::Paint && app.gizmo.tool == Tool::Rotate,
        "brush_tool" => app.mode == Mode::Paint && app.paint.tool == PaintTool::Brush,
        "eraser" => app.mode == Mode::Paint && app.paint.tool == PaintTool::Eraser,
        "fill_tool" => app.mode == Mode::Paint && app.paint.tool == PaintTool::Fill,
        "color_picker" => app.mode == Mode::Paint && app.paint.tool == PaintTool::Picker,
        "selection_tool" => app.mode == Mode::Paint && app.paint.tool == PaintTool::Select,
        "knife_tool" => false,
        "toggle_all_grids" | "toggle_ground_plane" => app.show_grid,
        "toggle_shading" => !app.solid_view,
        "toggle_sidebars" => app.shell.sidebars,
        "timeline_graph_editor" => app.anim.graph,
        "looped_animation_playback" => {
            crate::anim_panel::current_animation(app).is_some_and(|a| a.loop_mode == "loop")
        }
        "select_effect_animator" => app.anim.controllers.show_effects,
        "outliner" | "transform" | "element" | "textures" | "uv" => true,
        _ => return None,
    })
}

/// Runs an action. Returns false when it is not implemented.
pub fn run(app: &mut BlockrustApp, id: &str, ctx: &egui::Context) -> bool {
    match id {
        f if CREATABLE_FORMATS.contains(&f) => {
            let format: &'static str = CREATABLE_FORMATS
                .iter()
                .find(|x| **x == f)
                .copied()
                .unwrap_or("free");
            app.request(PendingAction::New(format));
        }
        "open_model" | "import_project" => app.open_dialog(),
        "save_project" | "export_over" => app.save(),
        "save_project_as" => app.save_as(),
        "close_project" => app.close_tab(app.shell.active_tab),
        "export_bedrock" => app.export("bedrock"),
        "export_blockmodel" => app.export("java"),
        "export_obj" => app.export("obj"),
        "export_gltf" => app.export("gltf"),
        "export_animation_file" | "save_all_animations" => app.export("bedrock_animation"),
        "load_animation_file" => app.import_animation_dialog(),
        "screenshot_model" | "screenshot" => app.screenshot(),
        "undo" => app.undo(),
        "redo" => app.redo(),
        "add_element" => {
            let pos = ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default();
            app.shell.context_menu = Some((
                crate::shell::add_element_menu(),
                pos + egui::vec2(-8.0, 12.0),
            ));
        }
        "add_cube" => app.add_cube(),
        "add_mesh" | "add_mesh_cube" => app.add_mesh(Primitive::Cube),
        "add_mesh_plane" => app.add_mesh(Primitive::Plane),
        "add_mesh_cylinder" => app.add_mesh(Primitive::Cylinder),
        "add_mesh_sphere" => app.add_mesh(Primitive::Sphere),
        "add_mesh_cone" => app.add_mesh(Primitive::Cone),
        "add_null_object" => app.add_null_object(),
        "add_group" => app.add_group(),
        "duplicate" => app.duplicate_selection(),
        "delete" => {
            if app.mesh_edit.is_some() {
                app.delete_mesh_selection();
            } else {
                app.delete_selection();
            }
        }
        "rename" => app.shell.rename = app.selection.first().copied(),
        "select_all" => {
            if app.mesh_edit.is_some() {
                app.select_all_vertices();
            } else {
                app.select_all();
            }
        }
        "unselect_all" => app.clear_selection(),
        "invert_selection" => {
            let all: Vec<_> = app.project.elements.iter().map(Element::uuid).collect();
            let inverted = all
                .into_iter()
                .filter(|u| !app.selection.contains(u))
                .collect();
            app.selection = inverted;
            app.changed();
        }
        "unlock_everything" => edit_elements(app, "Unlock Everything", true, |e| {
            if let Element::Cube(c) = e {
                c.locked = false;
            }
        }),
        "flip_x" => flip(app, 0, false),
        "flip_y" => flip(app, 1, false),
        "flip_z" => flip(app, 2, false),
        "flip_in_place_x" => flip(app, 0, true),
        "flip_in_place_y" => flip(app, 1, true),
        "flip_in_place_z" => flip(app, 2, true),
        "center_x" => center(app, &[0]),
        "center_y" => center(app, &[1]),
        "center_z" => center(app, &[2]),
        "center_lateral" => center(app, &[0, 2]),
        "rotate_x_cw" => rotate90(app, 0, 1.0),
        "rotate_x_ccw" => rotate90(app, 0, -1.0),
        "rotate_y_cw" => rotate90(app, 1, 1.0),
        "rotate_y_ccw" => rotate90(app, 1, -1.0),
        "rotate_z_cw" => rotate90(app, 2, 1.0),
        "rotate_z_ccw" => rotate90(app, 2, -1.0),
        "toggle_visibility" => {
            for id in app.selected_elements() {
                app.toggle_visibility(id);
            }
        }
        "toggle_locked" => edit_elements(app, "Toggle Lock", false, |e| {
            if let Element::Cube(c) = e {
                c.locked = !c.locked;
            }
        }),
        "toggle_export" => edit_elements(app, "Toggle Export", false, |e| {
            if let Element::Cube(c) = e {
                c.export = !c.export;
            }
        }),
        "toggle_autouv" => edit_elements(app, "Toggle Auto UV", false, |e| {
            if let Element::Cube(c) = e {
                c.autouv = if c.autouv == 0 { 1 } else { 0 };
            }
        }),
        "toggle_mirror_uv" | "uv_mirror_x" => edit_elements(app, "Mirror UV", false, |e| {
            if let Element::Cube(c) = e {
                c.mirror_uv = !c.mirror_uv;
            }
        }),
        "move_tool" => select_tool(app, Tool::Move),
        "resize_tool" => select_tool(app, Tool::Resize),
        "rotate_tool" => select_tool(app, Tool::Rotate),
        "knife_tool" => app.knife_selected(),
        "brush_tool" => paint_tool(app, PaintTool::Brush),
        "eraser" => paint_tool(app, PaintTool::Eraser),
        "fill_tool" => paint_tool(app, PaintTool::Fill),
        "color_picker" => paint_tool(app, PaintTool::Picker),
        "selection_tool" => paint_tool(app, PaintTool::Select),
        "swap_tools" => {
            app.gizmo.tool = match app.gizmo.tool {
                Tool::Move => Tool::Resize,
                Tool::Resize => Tool::Rotate,
                Tool::Rotate => Tool::Move,
            }
        }
        "toggle_all_grids" | "toggle_ground_plane" => {
            app.show_grid = !app.show_grid;
            app.changed();
        }
        "toggle_shading" => {
            app.solid_view = !app.solid_view;
            app.changed();
        }
        "toggle_sidebars" => app.shell.sidebars = !app.shell.sidebars,
        "reset_layout" => app.shell.sidebars = true,
        "focus_on_selection" => app.frame_all(),
        "extrude_mesh_selection" => app.extrude_selected_faces(),
        "loop_cut" => app.loop_cut_selected(),
        "add_animation" => crate::anim_panel::new_animation(app),
        "add_keyframe" => crate::anim_panel::add_keyframe_selected(app),
        "play_animation" => app.anim.playing = !app.anim.playing,
        "jump_to_timeline_start" => {
            app.anim.time = 0.0;
            app.changed();
        }
        "jump_to_timeline_end" => {
            if let Some(a) = crate::anim_panel::current_animation(app) {
                app.anim.time = a.length.max(a.max_keyframe_time());
                app.changed();
            }
        }
        "timeline_graph_editor" => app.anim.graph = !app.anim.graph,
        "select_effect_animator" => {
            app.anim.controllers.show_effects = !app.anim.controllers.show_effects
        }
        "add_animation_controller" => app.anim.show_controllers = true,
        "import_texture" => app.import_texture_dialog(),
        "create_texture" => app.new_texture(),
        "about_window" => app.shell.about = true,
        "plugins_window" => app.plugins.open = true,
        "ai_assistant" => app.ai.open = !app.ai.open,
        "reload_plugins" => app.plugins.reload(),
        "quickstart" => ctx.open_url(egui::OpenUrl::new_tab("https://blockbench.net/quickstart")),
        "wiki" => ctx.open_url(egui::OpenUrl::new_tab("https://blockbench.net/wiki")),
        "discord" => ctx.open_url(egui::OpenUrl::new_tab("https://discord.gg/blockbench")),
        "report_issue" => ctx.open_url(egui::OpenUrl::new_tab(
            "https://github.com/ferronatin/Blockrust/issues",
        )),
        "plugin_documentation" => ctx.open_url(egui::OpenUrl::new_tab(
            "https://www.blockbench.net/wiki/api/index",
        )),
        _ => return false,
    }
    true
}

fn select_tool(app: &mut BlockrustApp, tool: Tool) {
    if app.mode == Mode::Paint {
        app.set_mode(Mode::Edit);
    }
    app.gizmo.tool = tool;
}

fn paint_tool(app: &mut BlockrustApp, tool: PaintTool) {
    if app.mode != Mode::Paint {
        app.set_mode(Mode::Paint);
    }
    app.paint.tool = tool;
}

/// Applies `f` to the selected elements (or all, with `all`) as one undo step.
fn edit_elements(app: &mut BlockrustApp, label: &str, all: bool, f: impl Fn(&mut Element)) {
    let ids = if all {
        app.project.elements.iter().map(Element::uuid).collect()
    } else {
        app.selected_elements()
    };
    if ids.is_empty() {
        return;
    }
    app.history.edit(
        &mut app.project,
        label,
        Aspects::elements(ids.clone()),
        |p| {
            for id in &ids {
                if let Some(e) = p.element_mut(*id) {
                    f(e);
                }
            }
            ((), Aspects::default())
        },
    );
    app.changed();
}

/// Selection bounds (min, max) of cubes and meshes.
fn bounds(app: &BlockrustApp, ids: &[bb_core::Uuid]) -> Option<([f64; 3], [f64; 3])> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut any = false;
    for id in ids {
        match app.project.element(*id) {
            Some(Element::Cube(c)) => {
                for i in 0..3 {
                    lo[i] = lo[i].min(c.from[i]);
                    hi[i] = hi[i].max(c.to[i]);
                }
                any = true;
            }
            Some(Element::Mesh(m)) => {
                for (_, p) in &m.vertices {
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i] + m.origin[i]);
                        hi[i] = hi[i].max(p[i] + m.origin[i]);
                    }
                }
                any = true;
            }
            _ => {}
        }
    }
    any.then_some((lo, hi))
}

/// Blockbench's `flipSelection`: mirrors across the world center (Java
/// blocks: 8) or, in place, across the selection center.
fn flip(app: &mut BlockrustApp, axis: usize, in_place: bool) {
    let ids = app.selected_elements();
    let center = if in_place {
        bounds(app, &ids).map_or(0.0, |(lo, hi)| (lo[axis] + hi[axis]) / 2.0)
    } else if app.project.meta.model_format == "java_block" {
        8.0
    } else {
        0.0
    };
    edit_elements(app, "Flip Selection", false, |e| match e {
        Element::Cube(c) => {
            let (f, t) = (c.from[axis], c.to[axis]);
            c.from[axis] = 2.0 * center - t;
            c.to[axis] = 2.0 * center - f;
            c.origin[axis] = 2.0 * center - c.origin[axis];
            for i in 0..3 {
                if i != axis {
                    c.rotation[i] = -c.rotation[i];
                }
            }
            // East/west (or up/down, north/south) faces trade places.
            let (a, b) = match axis {
                0 => (1, 3),
                1 => (4, 5),
                _ => (0, 2),
            };
            c.faces.swap(a, b);
        }
        Element::Mesh(m) => {
            m.origin[axis] = 2.0 * center - m.origin[axis];
            for (_, p) in m.vertices.iter_mut() {
                p[axis] = -p[axis];
            }
            for i in 0..3 {
                if i != axis {
                    m.rotation[i] = -m.rotation[i];
                }
            }
            for (_, f) in m.faces.iter_mut() {
                f.vertices.reverse();
            }
        }
        Element::Other(_) => {}
    });
}

/// Blockbench's `centerElements`: moves the selection so its bounds are
/// centered on the world center on the given axes.
fn center(app: &mut BlockrustApp, axes: &[usize]) {
    let ids = app.selected_elements();
    let Some((lo, hi)) = bounds(app, &ids) else {
        return;
    };
    let target = if app.project.meta.model_format == "java_block" {
        8.0
    } else {
        0.0
    };
    let mut delta = [0.0; 3];
    for &a in axes {
        delta[a] = target - (lo[a] + hi[a]) / 2.0;
    }
    edit_elements(app, "Center Selection", false, |e| match e {
        Element::Cube(c) => {
            for (i, d) in delta.iter().enumerate() {
                c.from[i] += d;
                c.to[i] += d;
                c.origin[i] += d;
            }
        }
        Element::Mesh(m) => {
            for (o, d) in m.origin.iter_mut().zip(delta) {
                *o += d;
            }
        }
        Element::Other(_) => {}
    });
}

/// Blockbench's `rotateSelected`: turns the selection 90° around its center.
fn rotate90(app: &mut BlockrustApp, axis: usize, dir: f64) {
    let ids = app.selected_elements();
    let Some((lo, hi)) = bounds(app, &ids) else {
        return;
    };
    let c = [0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0);
    let (a, b) = match axis {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    // (p_a, p_b) -> (-p_b, p_a) around the center, for dir = +1.
    let turn = move |p: &mut [f64; 3]| {
        let (pa, pb) = (p[a] - c[a], p[b] - c[b]);
        p[a] = c[a] - dir * pb;
        p[b] = c[b] + dir * pa;
    };
    edit_elements(app, "Rotate Selection", false, |e| match e {
        Element::Cube(cube) => {
            let mut f = cube.from;
            let mut t = cube.to;
            turn(&mut f);
            turn(&mut t);
            for i in 0..3 {
                cube.from[i] = f[i].min(t[i]);
                cube.to[i] = f[i].max(t[i]);
            }
            turn(&mut cube.origin);
        }
        Element::Mesh(m) => {
            let mut o = m.origin;
            turn(&mut o);
            m.origin = o;
            for (_, p) in m.vertices.iter_mut() {
                let (pa, pb) = (p[a], p[b]);
                p[a] = -dir * pb;
                p[b] = dir * pa;
            }
        }
        Element::Other(_) => {}
    });
}
