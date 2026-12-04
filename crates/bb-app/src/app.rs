//! Application state, menus, shortcuts and file handling.

use std::path::{Path, PathBuf};

use bb_core::element::{Cube, Element, FaceDirection, FaceTexture};
use bb_core::outliner::{self, OutlinerNode};
use bb_core::{Group, Project, Texture, Uuid};
use bb_formats::bbmodel;
use bb_history::{Aspects, History};
use bb_render::{OrbitCamera, Viewport};
use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};

use crate::gizmo::GizmoState;
use crate::textures_panel::Thumbnails;

/// Model formats offered in File > New, with Blockbench's ids and names.
pub const NEW_FORMATS: &[(&str, &str)] = &[
    ("java_block", "Java Block/Item"),
    ("bedrock", "Bedrock Entity"),
    ("modded_entity", "Modded Entity"),
    ("free", "Generic Model"),
];

/// Blockbench's main modes (tabs in the top right).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Edit,
    Paint,
    Animate,
}

/// Mesh edit mode: which mesh is being edited and what is selected in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshEdit {
    pub mesh: Uuid,
    pub vertices: Vec<String>,
    pub faces: Vec<String>,
    pub edges: Vec<(String, String)>,
}

/// Primitive meshes offered in Edit > Add Mesh.
#[derive(Clone, Copy, Debug)]
pub enum Primitive {
    Cube,
    Plane,
    Cylinder,
    Sphere,
    Cone,
}

/// Something that would discard unsaved changes, waiting for confirmation.
#[derive(Clone, Debug)]
pub enum PendingAction {
    New(&'static str),
    Open(PathBuf),
    Quit,
}

pub struct BlockrustApp {
    pub project: Project,
    pub history: History,
    pub path: Option<PathBuf>,
    pub selection: Vec<Uuid>,
    pub camera: OrbitCamera,
    pub viewport: Option<Viewport>,
    pub viewport_texture: Option<(egui::TextureId, u64)>,
    /// Bumped on every change that affects what the viewport shows.
    pub revision: u64,
    pub rendered_revision: Option<u64>,
    pub textures_revision: u64,
    pub synced_textures_revision: Option<u64>,
    pub show_grid: bool,
    pub solid_view: bool,
    pub gizmo: GizmoState,
    pub mode: Mode,
    pub mesh_edit: Option<MeshEdit>,
    pub show_uv_editor: bool,
    pub uv_view: crate::uv_panel::UvView,
    /// Texture chosen in the textures panel (used by the UV editor and painting).
    pub active_texture: Option<Uuid>,
    pub paint: crate::paint::PaintState,
    pub anim: crate::anim_panel::AnimState,
    pub thumbnails: Thumbnails,
    /// Label of the edit currently being recorded by drag values and text fields.
    pub edit_label: String,
    pub pending: Option<PendingAction>,
    pub allow_close: bool,
    pub status: String,
    pub frame_ms: f32,
    /// Modification time of the open file, to reload it when another
    /// program (e.g. the Blockrust MCP server) writes it.
    pub file_mtime: Option<std::time::SystemTime>,
    last_file_check: Option<std::time::Instant>,
}

impl BlockrustApp {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<PathBuf>) -> Self {
        apply_style(&cc.egui_ctx);
        let mut app = BlockrustApp {
            project: Project::new("java_block"),
            history: History::default(),
            path: None,
            selection: Vec::new(),
            camera: OrbitCamera::default(),
            viewport: None,
            viewport_texture: None,
            revision: 0,
            rendered_revision: None,
            textures_revision: 0,
            synced_textures_revision: None,
            show_grid: true,
            solid_view: false,
            gizmo: GizmoState::default(),
            mode: Mode::Edit,
            mesh_edit: None,
            show_uv_editor: true,
            uv_view: Default::default(),
            active_texture: None,
            paint: Default::default(),
            anim: Default::default(),
            thumbnails: Thumbnails::default(),
            edit_label: String::new(),
            pending: None,
            allow_close: false,
            status: "Ready".into(),
            frame_ms: 0.0,
            file_mtime: None,
            last_file_check: None,
        };
        app.new_project("java_block");
        if let Some(file) = file {
            app.open_path(&file);
        }
        app
    }

    // ------------------------------------------------------------ changes --

    /// Call after anything visible in the viewport changed.
    pub fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn textures_changed(&mut self) {
        self.textures_revision += 1;
        self.changed();
    }

    pub fn set_status(&mut self, text: impl Into<String>) {
        self.status = text.into();
    }

    /// Starts recording an edit made by a widget (no-op while one is open).
    pub fn begin_edit(&mut self, label: &str, aspects: Aspects) {
        if !self.history.is_editing() {
            self.history.begin(&self.project, aspects);
            self.edit_label = label.to_owned();
        }
    }

    /// Closes the open widget edit once the pointer is released and no text
    /// field has focus, so a whole drag becomes one undo step.
    fn finish_idle_edit(&mut self, ctx: &egui::Context) {
        if !self.history.is_editing() || self.gizmo.is_dragging() || self.paint.is_painting() {
            return;
        }
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.memory(|m| m.focused().is_some());
        if !busy {
            let label = std::mem::take(&mut self.edit_label);
            self.history
                .finish(&self.project, label, &Aspects::default());
        }
    }

    pub fn undo(&mut self) {
        if let Some(label) = self.history.undo(&mut self.project) {
            self.after_history_jump();
            self.set_status(format!("Undo: {label}"));
        }
    }

    pub fn redo(&mut self) {
        if let Some(label) = self.history.redo(&mut self.project) {
            self.after_history_jump();
            self.set_status(format!("Redo: {label}"));
        }
    }

    fn after_history_jump(&mut self) {
        let project = &self.project;
        self.selection
            .retain(|u| project.element(*u).is_some() || project.group(*u).is_some());
        self.validate_mesh_edit();
        self.textures_changed();
    }

    /// Drops mesh edit selection that no longer exists (after undo, delete...).
    pub fn validate_mesh_edit(&mut self) {
        let Some(edit) = &mut self.mesh_edit else {
            return;
        };
        match self.project.element(edit.mesh).and_then(Element::as_mesh) {
            Some(mesh) => {
                edit.vertices.retain(|k| mesh.vertex(k).is_some());
                edit.faces.retain(|k| mesh.face(k).is_some());
                edit.edges
                    .retain(|(a, b)| !mesh.faces_with_edge(a, b).is_empty());
            }
            None => self.mesh_edit = None,
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.anim.playing = false;
        self.mesh_edit = None;
        self.gizmo.cancel();
        self.changed();
    }

    // ---------------------------------------------------------- mesh edit --

    /// Tab: enters vertex editing for the selected mesh, or leaves it.
    pub fn toggle_mesh_edit(&mut self) {
        if self.mesh_edit.take().is_some() {
            self.set_status("Left mesh edit mode");
        } else if let [one] = self.selection.as_slice()
            && self
                .project
                .element(*one)
                .is_some_and(|e| e.as_mesh().is_some())
        {
            self.mesh_edit = Some(MeshEdit {
                mesh: *one,
                ..Default::default()
            });
            self.set_status(
                "Mesh edit mode: click vertices or faces, Shift+E extrudes, Tab leaves",
            );
        } else {
            self.set_status("Select one mesh to edit its vertices (Tab)");
        }
        self.changed();
    }

    /// Selects a vertex (additive with Shift/Ctrl).
    pub fn select_vertex(&mut self, key: String, additive: bool) {
        let Some(edit) = &mut self.mesh_edit else {
            return;
        };
        edit.faces.clear();
        edit.edges.clear();
        if additive {
            if let Some(i) = edit.vertices.iter().position(|k| *k == key) {
                edit.vertices.remove(i);
            } else {
                edit.vertices.push(key);
            }
        } else {
            edit.vertices = vec![key];
        }
        self.changed();
    }

    /// Selects an edge and its two vertices.
    pub fn select_edge(&mut self, a: String, b: String, additive: bool) {
        let Some(edit) = &mut self.mesh_edit else {
            return;
        };
        edit.faces.clear();
        if !additive {
            edit.edges.clear();
            edit.vertices.clear();
        }
        let same = |e: &(String, String)| (e.0 == a && e.1 == b) || (e.0 == b && e.1 == a);
        if let Some(i) = edit.edges.iter().position(same) {
            edit.edges.remove(i);
        } else {
            for v in [&a, &b] {
                if !edit.vertices.contains(v) {
                    edit.vertices.push(v.clone());
                }
            }
            edit.edges.push((a, b));
        }
        self.changed();
    }

    /// Loop cut through the selected edge (or the edge between the two
    /// selected vertices).
    pub fn loop_cut_selected(&mut self) {
        let Some(edit) = self.mesh_edit.clone() else {
            return;
        };
        let edge = edit
            .edges
            .last()
            .cloned()
            .or_else(|| match edit.vertices.as_slice() {
                [a, b] => Some((a.clone(), b.clone())),
                _ => None,
            });
        let Some((a, b)) = edge else {
            return self
                .set_status("Loop cut: select the edge the new loop should cross (click an edge)");
        };
        let new = self.history.edit(
            &mut self.project,
            "Loop Cut",
            Aspects::elements([edit.mesh]),
            |p| {
                let keys = p
                    .element_mut(edit.mesh)
                    .and_then(Element::as_mesh_mut)
                    .map(|m| m.loop_cut(&a, &b, 0.5))
                    .unwrap_or_default();
                (keys, Aspects::default())
            },
        );
        if new.is_empty() {
            self.set_status("Loop cut needs quads on both sides of the edge");
        } else {
            self.set_status(format!("Loop cut: {} new vertices", new.len()));
            if let Some(e) = &mut self.mesh_edit {
                e.vertices = new;
                e.faces.clear();
                e.edges.clear();
            }
        }
        self.changed();
    }

    /// Knife: connects the two selected vertices across their shared face.
    pub fn knife_selected(&mut self) {
        let Some(edit) = self.mesh_edit.clone() else {
            return;
        };
        let [a, b] = edit.vertices.as_slice() else {
            return self.set_status("Knife: select exactly two vertices of the same face");
        };
        let (a, b) = (a.clone(), b.clone());
        let done = self.history.edit(
            &mut self.project,
            "Knife",
            Aspects::elements([edit.mesh]),
            |p| {
                let r = p
                    .element_mut(edit.mesh)
                    .and_then(Element::as_mesh_mut)
                    .and_then(|m| m.connect_vertices(&a, &b));
                (r.is_some(), Aspects::default())
            },
        );
        if done {
            if let Some(e) = &mut self.mesh_edit {
                e.edges = vec![(a, b)];
            }
            self.set_status("Knife: face split in two");
        } else {
            self.set_status(
                "Knife: the two vertices must share a face and not already be connected",
            );
        }
        self.changed();
    }

    /// Selects a face and its vertices.
    pub fn select_face(&mut self, key: String, additive: bool) {
        let Some(edit) = &mut self.mesh_edit else {
            return;
        };
        let Some(mesh) = self.project.element(edit.mesh).and_then(Element::as_mesh) else {
            return;
        };
        let Some(face) = mesh.face(&key) else { return };
        if !additive {
            edit.faces.clear();
            edit.vertices.clear();
        }
        edit.edges.clear();
        if let Some(i) = edit.faces.iter().position(|k| *k == key) {
            edit.faces.remove(i);
        } else {
            edit.faces.push(key);
            for v in &face.vertices {
                if !edit.vertices.contains(v) {
                    edit.vertices.push(v.clone());
                }
            }
        }
        self.changed();
    }

    pub fn select_all_vertices(&mut self) {
        let Some(edit) = &mut self.mesh_edit else {
            return;
        };
        if let Some(mesh) = self.project.element(edit.mesh).and_then(Element::as_mesh) {
            edit.vertices = mesh.vertices.iter().map(|(k, _)| k.clone()).collect();
            edit.faces = mesh.faces.iter().map(|(k, _)| k.clone()).collect();
        }
        self.changed();
    }

    pub fn extrude_selected_faces(&mut self) {
        let Some(edit) = self.mesh_edit.clone() else {
            return;
        };
        if edit.faces.is_empty() {
            return self.set_status("Select faces to extrude (click a face in edit mode)");
        }
        let uv = self.project.resolution.width;
        let moved = self.history.edit(
            &mut self.project,
            "Extrude",
            Aspects::elements([edit.mesh]),
            |p| {
                let faces = p
                    .element_mut(edit.mesh)
                    .and_then(Element::as_mesh_mut)
                    .map(|m| m.extrude_faces(&edit.faces, 1.0, uv))
                    .unwrap_or_default();
                (faces, Aspects::default())
            },
        );
        // Keep the extruded faces selected so the gizmo can pull them further.
        if let Some(e) = &mut self.mesh_edit {
            e.faces.clear();
            e.vertices.clear();
        }
        for f in moved {
            self.select_face(f, true);
        }
        self.set_status("Extruded 1 unit: drag the gizmo to adjust");
        self.changed();
    }

    pub fn delete_mesh_selection(&mut self) {
        let Some(edit) = self.mesh_edit.clone() else {
            return;
        };
        self.history.edit(
            &mut self.project,
            "Delete Mesh Parts",
            Aspects::elements([edit.mesh]),
            |p| {
                if let Some(m) = p.element_mut(edit.mesh).and_then(Element::as_mesh_mut) {
                    if !edit.faces.is_empty() {
                        m.delete_faces(&edit.faces);
                    } else if !edit.edges.is_empty() {
                        let faces: Vec<String> = edit
                            .edges
                            .iter()
                            .flat_map(|(a, b)| m.faces_with_edge(a, b))
                            .collect();
                        m.delete_faces(&faces);
                    } else {
                        m.delete_vertices(&edit.vertices);
                    }
                }
                ((), Aspects::default())
            },
        );
        self.validate_mesh_edit();
        self.changed();
    }

    pub fn add_mesh(&mut self, primitive: Primitive) {
        let parent = self.insertion_parent();
        let uv = self.project.resolution.width;
        let mut mesh = match primitive {
            Primitive::Cube => bb_core::Mesh::cube(4.0, uv),
            Primitive::Plane => bb_core::Mesh::plane(8.0, uv),
            Primitive::Cylinder => bb_core::Mesh::cylinder(2.0, 4.0, 12, uv),
            Primitive::Sphere => bb_core::Mesh::icosphere(2.0, 1, uv),
            Primitive::Cone => bb_core::Mesh::cone(2.0, 4.0, 8, uv),
        };
        if self.project.meta.model_format == "java_block" {
            mesh.origin = [8.0, 0.0, 8.0];
        }
        if let Some(g) = parent.and_then(|p| self.project.group(p)) {
            mesh.origin = g.origin;
        }
        mesh.color = (self.project.elements.len() % bb_core::MARKER_COLORS.len()) as i64;
        if let Some(t) = self.project.textures.first() {
            for (_, f) in mesh.faces.iter_mut() {
                f.texture = FaceTexture::Texture(t.uuid);
            }
        }
        let id = self.history.edit(
            &mut self.project,
            "Add Mesh",
            Aspects::structure([], []),
            |p| {
                let id = p.add_element(Element::Mesh(mesh), parent);
                (id, Aspects::elements([id]))
            },
        );
        self.selection = vec![id];
        self.mesh_edit = None;
        self.changed();
    }

    // ---------------------------------------------------------- selection --

    pub fn select(&mut self, uuid: Uuid, additive: bool) {
        if additive {
            if let Some(pos) = self.selection.iter().position(|u| *u == uuid) {
                self.selection.remove(pos);
            } else {
                self.selection.push(uuid);
            }
        } else {
            self.selection = vec![uuid];
        }
        self.changed();
    }

    pub fn clear_selection(&mut self) {
        if !self.selection.is_empty() {
            self.selection.clear();
            self.changed();
        }
    }

    pub fn select_all(&mut self) {
        self.selection = self.project.elements.iter().map(Element::uuid).collect();
        self.changed();
    }

    /// Selected elements plus every element inside selected groups.
    pub fn selected_elements(&self) -> Vec<Uuid> {
        use std::collections::HashSet;
        let elements: HashSet<Uuid> = self.project.elements.iter().map(Element::uuid).collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for u in &self.selection {
            if elements.contains(u) {
                if seen.insert(*u) {
                    out.push(*u);
                }
            } else if let Some(node) = outliner::find(&self.project.outliner, *u) {
                for id in outliner::subtree_uuids(node) {
                    if elements.contains(&id) && seen.insert(id) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    pub fn selected_groups_deep(&self) -> Vec<Uuid> {
        let mut out = Vec::new();
        for u in &self.selection {
            if let Some(node) = outliner::find(&self.project.outliner, *u) {
                for id in outliner::subtree_uuids(node) {
                    if self.project.group(id).is_some() && !out.contains(&id) {
                        out.push(id);
                    }
                }
            }
        }
        out
    }

    /// Group new nodes are added to: the selected group, or the parent of
    /// the selected element.
    fn insertion_parent(&self) -> Option<Uuid> {
        let first = *self.selection.first()?;
        if self.project.group(first).is_some() {
            Some(first)
        } else {
            self.project.parent_of(first)
        }
    }

    // ------------------------------------------------------------ editing --

    pub fn add_cube(&mut self) {
        let parent = self.insertion_parent();
        let (from, to) = if self.project.meta.model_format == "java_block" {
            ([7.0, 0.0, 7.0], [9.0, 2.0, 9.0])
        } else {
            ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0])
        };
        let default_texture = self.project.textures.first().map(|t| t.uuid);
        let mut cube = Cube {
            from,
            to,
            origin: [(from[0] + to[0]) / 2.0, from[1], (from[2] + to[2]) / 2.0],
            box_uv: self.project.meta.box_uv,
            color: (self.project.elements.len() % bb_core::MARKER_COLORS.len()) as i64,
            ..Default::default()
        };
        if let Some(parent) = parent.and_then(|p| self.project.group(p)) {
            cube.origin = parent.origin;
        }
        for dir in FaceDirection::ALL {
            let face = cube.face_mut(dir);
            face.uv = [0.0, 0.0, 2.0, 2.0];
            if let Some(t) = default_texture {
                face.texture = FaceTexture::Texture(t);
            }
        }
        cube.apply_box_uv();
        let id = self.history.edit(
            &mut self.project,
            "Add Cube",
            Aspects::structure([], []),
            |p| {
                let id = p.add_element(Element::Cube(cube), parent);
                (id, Aspects::elements([id]))
            },
        );
        self.selection = vec![id];
        self.changed();
    }

    pub fn add_group(&mut self) {
        let parent = self.insertion_parent();
        let origin = parent
            .and_then(|p| self.project.group(p))
            .map(|g| g.origin)
            .unwrap_or_default();
        let group = Group {
            origin,
            ..Default::default()
        };
        let id = self.history.edit(
            &mut self.project,
            "Add Group",
            Aspects::structure([], []),
            |p| {
                let id = p.add_group(group, parent);
                (id, Aspects::groups([id]))
            },
        );
        self.selection = vec![id];
        self.changed();
    }

    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let mut elements = Vec::new();
        let mut groups = Vec::new();
        for u in &self.selection {
            if let Some(node) = outliner::find(&self.project.outliner, *u) {
                for id in outliner::subtree_uuids(node) {
                    if self.project.element(id).is_some() {
                        elements.push(id);
                    } else {
                        groups.push(id);
                    }
                }
            }
        }
        let selection = std::mem::take(&mut self.selection);
        self.history.edit(
            &mut self.project,
            "Delete",
            Aspects::structure(elements, groups),
            |p| {
                for u in &selection {
                    p.remove_node(*u);
                }
                ((), Aspects::default())
            },
        );
        self.changed();
    }

    pub fn duplicate_selection(&mut self) {
        let ids: Vec<Uuid> = self
            .selection
            .iter()
            .copied()
            .filter(|u| self.project.element(*u).is_some())
            .collect();
        if ids.is_empty() {
            return;
        }
        let new_ids = self.history.edit(
            &mut self.project,
            "Duplicate",
            Aspects::structure([], []),
            |p| {
                let mut new_ids = Vec::new();
                for id in &ids {
                    let parent = p.parent_of(*id);
                    let copy = p.element(*id).expect("filtered above").duplicate();
                    new_ids.push(p.add_element(copy, parent));
                }
                let added = Aspects::elements(new_ids.clone());
                (new_ids, added)
            },
        );
        self.selection = new_ids;
        self.changed();
    }

    pub fn toggle_visibility(&mut self, uuid: Uuid) {
        if self.project.element(uuid).is_some() {
            self.history.edit(
                &mut self.project,
                "Toggle Visibility",
                Aspects::elements([uuid]),
                |p| {
                    if let Some(e) = p.element_mut(uuid) {
                        let v = e.visible();
                        e.set_visible(!v);
                    }
                    ((), Aspects::default())
                },
            );
        } else if self.project.group(uuid).is_some() {
            self.history.edit(
                &mut self.project,
                "Toggle Visibility",
                Aspects::groups([uuid]),
                |p| {
                    if let Some(g) = p.group_mut(uuid) {
                        g.visibility = !g.visibility;
                    }
                    ((), Aspects::default())
                },
            );
        }
        self.changed();
    }

    pub fn move_node(&mut self, uuid: Uuid, parent: Option<Uuid>, index: Option<usize>) {
        let moved = self.history.edit(
            &mut self.project,
            "Move in Outliner",
            Aspects::structure([], []),
            |p| (p.move_node(uuid, parent, index), Aspects::default()),
        );
        if moved {
            self.changed();
        }
    }

    pub fn set_group_open(&mut self, uuid: Uuid, open: bool) {
        if let Some(OutlinerNode::Group { is_open, .. }) =
            outliner::find_mut(&mut self.project.outliner, uuid)
        {
            *is_open = open;
        }
    }

    // --------------------------------------------------------------- files --

    pub fn project_dir(&self) -> Option<PathBuf> {
        self.path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf))
    }

    pub fn request(&mut self, action: PendingAction) {
        if self.history.is_dirty() {
            self.pending = Some(action);
        } else {
            self.run(action);
        }
    }

    fn run(&mut self, action: PendingAction) {
        match action {
            PendingAction::New(format) => self.new_project(format),
            PendingAction::Open(path) => self.open_path(&path),
            PendingAction::Quit => self.allow_close = true,
        }
    }

    pub fn new_project(&mut self, format: &str) {
        self.project = Project::new(format);
        self.path = None;
        self.reset_after_load();
        self.camera = OrbitCamera::default();
        if format == "java_block" {
            self.camera.target = glam::Vec3::new(8.0, 8.0, 8.0);
        }
        let name = NEW_FORMATS
            .iter()
            .find(|(id, _)| *id == format)
            .map_or(format, |f| f.1);
        self.set_status(format!("New {name} project"));
    }

    pub fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("All supported", &["bbmodel", "json"])
            .add_filter("Blockbench Model", &["bbmodel"])
            .add_filter("Java / Bedrock model", &["json"]);
        if let Some(dir) = self.project_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.request(PendingAction::Open(path));
        }
    }

    pub fn open_path(&mut self, path: &Path) {
        let start = std::time::Instant::now();
        let is_json = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("json"));
        if is_json
            && let Ok(text) = std::fs::read_to_string(path)
            && !text.contains("minecraft:geometry")
            && !text.contains("\"geometry.")
        {
            if text.contains("\"animation_controllers\"") {
                self.import_controllers_text(&text, path);
                return;
            }
            if text.contains("\"animations\"") && !text.contains("\"elements\"") {
                self.import_animations_text(&text, path);
                return;
            }
        }
        let result = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                if !is_json {
                    return bbmodel::parse(&text).map_err(|e| e.to_string());
                }
                // Bedrock geometry first (it has a distinctive key), then Java.
                if text.contains("minecraft:geometry") || text.contains("\"geometry.") {
                    bb_formats::bedrock::parse(&text).map_err(|e| e.to_string())
                } else {
                    bb_formats::java_block::parse(&text, Some(path)).map_err(|e| e.to_string())
                }
            });
        match result {
            Ok(mut project) => {
                if project.name.is_empty() {
                    project.name = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
                self.project = project;
                // Imported JSON is not a project file: Save asks for a .bbmodel.
                self.path = (!is_json).then(|| path.to_path_buf());
                self.file_mtime = file_mtime(path);
                self.reset_after_load();
                self.frame_all();
                self.set_status(format!(
                    "Opened {} ({} elements) in {:.1} ms",
                    path.display(),
                    self.project.elements.len(),
                    start.elapsed().as_secs_f64() * 1000.0
                ));
            }
            Err(e) => self.set_status(format!("Could not open {}: {e}", path.display())),
        }
    }

    /// Adds the animations of a Bedrock `.animation.json` file to the project.
    pub fn import_animations_text(&mut self, text: &str, path: &Path) {
        match bb_anim::bedrock::parse(&self.project, text) {
            Ok(list) => {
                let n = list.len();
                let first = list.first().map(|a| a.uuid);
                self.history
                    .begin(&self.project, Aspects::default().with_animations());
                for a in list {
                    // Replace animations with the same name, like Blockbench.
                    self.project.animations.retain(|x| x.name != a.name);
                    self.project.animations.push(a);
                }
                self.history
                    .finish(&self.project, "Import Animations", &Aspects::default());
                if let Some(id) = first {
                    self.anim.current = Some(id);
                }
                self.set_mode(Mode::Animate);
                self.changed();
                self.set_status(format!("Imported {n} animation(s) from {}", path.display()));
            }
            Err(e) => self.set_status(format!("Could not import {}: {e}", path.display())),
        }
    }

    /// Adds the controllers of a Bedrock `.animation_controllers.json` file.
    pub fn import_controllers_text(&mut self, text: &str, path: &Path) {
        match bb_anim::bedrock::parse_controllers(&self.project, text) {
            Ok(list) => {
                let n = list.len();
                self.history
                    .begin(&self.project, Aspects::default().with_animations());
                let mut all = bb_core::controller::load(&self.project);
                for c in list {
                    all.retain(|x| x.name != c.name);
                    all.push(c);
                }
                bb_core::controller::store(&mut self.project, &all);
                self.history
                    .finish(&self.project, "Import Controllers", &Aspects::default());
                self.set_mode(Mode::Animate);
                self.anim.show_controllers = true;
                self.changed();
                self.set_status(format!(
                    "Imported {n} controller(s) from {}",
                    path.display()
                ));
            }
            Err(e) => self.set_status(format!("Could not import {}: {e}", path.display())),
        }
    }

    pub fn import_animation_dialog(&mut self) {
        let mut dialog =
            rfd::FileDialog::new().add_filter("Bedrock animation / controllers", &["json"]);
        if let Some(dir) = self.project_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(&path);
        }
    }

    /// Reloads the open `.bbmodel` when another program changed it and
    /// there are no unsaved edits (checked about once a second).
    fn reload_if_changed(&mut self, ctx: &egui::Context) {
        let now = std::time::Instant::now();
        if self
            .last_file_check
            .is_some_and(|t| now.duration_since(t).as_secs_f32() < 1.0)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
            return;
        }
        self.last_file_check = Some(now);
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        let Some(path) = self.path.clone() else {
            return;
        };
        let mtime = file_mtime(&path);
        if mtime.is_none() || mtime == self.file_mtime {
            return;
        }
        if self.history.is_dirty() {
            self.file_mtime = mtime;
            self.set_status(
                "The file changed on disk; you have unsaved edits, so it was not reloaded",
            );
            return;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        match bbmodel::parse(&text) {
            Ok(project) => {
                let camera = self.camera;
                let mode = self.mode;
                let current_anim = self.anim.current;
                self.project = project;
                self.reset_after_load();
                self.camera = camera;
                self.anim.current = current_anim;
                if mode != self.mode {
                    self.set_mode(mode);
                }
                self.file_mtime = mtime;
                self.set_status(format!("Reloaded {} (changed on disk)", path.display()));
            }
            Err(_) => {
                // Probably caught mid-write: try again next second.
            }
        }
    }

    pub fn add_null_object(&mut self) {
        let parent = self.insertion_parent();
        let position = parent
            .and_then(|p| self.project.group(p))
            .map_or([0.0; 3], |g| g.origin);
        let null = bb_core::OtherElement::null_object("null_object", position);
        let id = self.history.edit(
            &mut self.project,
            "Add Null Object",
            Aspects::structure([], []),
            |p| {
                let id = p.add_element(Element::Other(null), parent);
                (id, Aspects::elements([id]))
            },
        );
        self.selection = vec![id];
        self.changed();
    }

    fn reset_after_load(&mut self) {
        self.history.clear();
        self.selection.clear();
        self.mesh_edit = None;
        self.gizmo = GizmoState::default();
        self.thumbnails = Thumbnails::default();
        self.active_texture = None;
        self.paint.reset_canvases();
        self.anim.reset();
        self.textures_changed();
    }

    /// Exports with a codec through a save dialog.
    pub fn export(&mut self, kind: &str) {
        let (filter, ext, text) = match kind {
            "java" => (
                "Java block model",
                "json",
                bb_formats::java_block::compile(&self.project),
            ),
            "bedrock" => (
                "Bedrock geometry",
                "geo.json",
                bb_formats::bedrock::compile(&self.project),
            ),
            "bedrock_animation" => (
                "Bedrock animation",
                "animation.json",
                bb_anim::bedrock::compile(&self.project),
            ),
            "bedrock_controllers" => (
                "Bedrock animation controllers",
                "animation_controllers.json",
                bb_core::controller::compile(&bb_core::controller::load(&self.project)),
            ),
            _ => return,
        };
        let name = if self.project.name.is_empty() {
            "model"
        } else {
            &self.project.name
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter(filter, &["json"])
            .set_file_name(format!("{name}.{ext}"));
        if let Some(dir) = self.project_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            match std::fs::write(&path, text) {
                Ok(()) => self.set_status(format!("Exported {}", path.display())),
                Err(e) => self.set_status(format!("Could not export {}: {e}", path.display())),
            }
        }
    }

    pub fn save(&mut self) {
        match self.path.clone() {
            Some(path) => self.save_to(&path),
            None => self.save_as(),
        }
    }

    pub fn save_as(&mut self) {
        let name = if self.project.name.is_empty() {
            "model"
        } else {
            &self.project.name
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Blockbench Model", &["bbmodel"])
            .set_file_name(format!("{name}.bbmodel"));
        if let Some(dir) = self.project_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            self.save_to(&path);
        }
    }

    fn save_to(&mut self, path: &Path) {
        // Store computed box UVs in the faces, like Blockbench does.
        let mut copy = self.project.clone();
        for e in &mut copy.elements {
            if let Some(c) = e.as_cube_mut() {
                c.apply_box_uv();
            }
        }
        match std::fs::write(path, bbmodel::compile(&copy, false)) {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.file_mtime = file_mtime(path);
                self.history.mark_saved();
                self.set_status(format!("Saved {}", path.display()));
            }
            Err(e) => self.set_status(format!("Could not save {}: {e}", path.display())),
        }
    }

    pub fn import_texture_dialog(&mut self) {
        let files = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .pick_files();
        for path in files.unwrap_or_default() {
            self.import_texture(&path);
        }
    }

    pub fn import_texture(&mut self, path: &Path) {
        use base64::Engine;
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return self.set_status(format!("Could not read {}: {e}", path.display())),
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            return self.set_status(format!("{} is not a valid image", path.display()));
        };
        let texture = Texture {
            name: path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: Some(path.display().to_string()),
            source: Some(format!(
                "data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(&bytes)
            )),
            width: Some(img.width()),
            height: Some(img.height()),
            uv_width: Some(self.project.resolution.width),
            uv_height: Some(self.project.resolution.height),
            ..Default::default()
        };
        let apply_to_untextured = self.project.textures.is_empty();
        let tid = texture.uuid;
        let cubes: Vec<Uuid> = self.project.elements.iter().map(Element::uuid).collect();
        self.history.edit(
            &mut self.project,
            "Add Texture",
            Aspects::elements(cubes).with_textures(),
            |p| {
                p.textures.push(texture);
                // First texture of a project: put it on every blank face,
                // which is what users expect after importing a skin.
                if apply_to_untextured {
                    for e in &mut p.elements {
                        if let Some(c) = e.as_cube_mut() {
                            for f in c.faces.iter_mut() {
                                if f.texture == FaceTexture::Blank {
                                    f.texture = FaceTexture::Texture(tid);
                                }
                            }
                        }
                    }
                }
                ((), Aspects::default())
            },
        );
        self.textures_changed();
        self.set_status(format!("Imported texture {}", path.display()));
    }

    /// Creates a transparent texture of the project's texture size.
    pub fn new_texture(&mut self) {
        let (w, h) = (
            self.project.resolution.width.max(1.0) as u32,
            self.project.resolution.height.max(1.0) as u32,
        );
        let mut texture = Texture {
            name: format!("texture{}.png", self.project.textures.len() + 1),
            ..Default::default()
        };
        bb_texture::Canvas::blank(w, h).write_to(&mut texture);
        texture.uv_width = Some(self.project.resolution.width);
        texture.uv_height = Some(self.project.resolution.height);
        let tid = texture.uuid;
        self.history.edit(
            &mut self.project,
            "Create Texture",
            Aspects::default().with_textures(),
            |p| {
                p.textures.push(texture);
                ((), Aspects::default())
            },
        );
        self.active_texture = Some(tid);
        self.textures_changed();
        self.set_status("Created a blank texture: apply it to cubes, then paint");
    }

    pub fn apply_texture_to_selection(&mut self, texture: Uuid) {
        let ids = self.selected_elements();
        if ids.is_empty() {
            return;
        }
        self.history.edit(
            &mut self.project,
            "Apply Texture",
            Aspects::elements(ids.clone()),
            |p| {
                for id in &ids {
                    if let Some(c) = p.element_mut(*id).and_then(Element::as_cube_mut) {
                        for f in c.faces.iter_mut() {
                            if f.texture != FaceTexture::Disabled {
                                f.texture = FaceTexture::Texture(texture);
                            }
                        }
                    }
                }
                ((), Aspects::default())
            },
        );
        self.changed();
    }

    pub fn remove_texture(&mut self, texture: Uuid) {
        let cubes: Vec<Uuid> = self.project.elements.iter().map(Element::uuid).collect();
        self.history.edit(
            &mut self.project,
            "Delete Texture",
            Aspects::elements(cubes).with_textures(),
            |p| {
                p.textures.retain(|t| t.uuid != texture);
                for e in &mut p.elements {
                    if let Some(c) = e.as_cube_mut() {
                        for f in c.faces.iter_mut() {
                            if f.texture == FaceTexture::Texture(texture) {
                                f.texture = FaceTexture::Blank;
                            }
                        }
                    }
                }
                ((), Aspects::default())
            },
        );
        self.textures_changed();
    }

    pub fn frame_all(&mut self) {
        let bounds = if self.selection.is_empty() {
            self.project.bounds()
        } else {
            crate::gizmo::selection_bounds(self)
        };
        if let Some((min, max)) = bounds {
            self.camera.frame(min.into(), max.into());
        }
    }

    // ------------------------------------------------------------------ UI --

    fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("{} (unsaved)", self.project.name));
        let dirty = if self.history.is_dirty() { "*" } else { "" };
        format!("{name}{dirty} - Blockrust")
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let text_focus = ctx.memory(|m| m.focused().is_some());
        let shortcut = |mods: Modifiers, key: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(mods, key)))
        };
        let cmd = Modifiers::COMMAND;
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;

        if shortcut(cmd_shift, Key::Z) || shortcut(cmd, Key::Y) {
            self.redo();
        }
        if shortcut(cmd, Key::Z) {
            self.undo();
        }
        if shortcut(cmd_shift, Key::S) {
            self.save_as();
        } else if shortcut(cmd, Key::S) {
            self.save();
        }
        if shortcut(cmd, Key::O) {
            self.open_dialog();
        }
        if shortcut(cmd, Key::N) {
            self.add_cube();
        }
        if shortcut(cmd, Key::G) {
            self.add_group();
        }
        if text_focus {
            return;
        }
        if self.mode == Mode::Paint {
            crate::paint::shortcuts(self, ctx);
        }
        if shortcut(cmd, Key::D) {
            self.duplicate_selection();
        }
        if shortcut(cmd, Key::A) {
            if self.mesh_edit.is_some() {
                self.select_all_vertices();
            } else {
                self.select_all();
            }
        }
        if self.mode == Mode::Animate && shortcut(Modifiers::NONE, Key::Space) {
            crate::anim_panel::toggle_play(self);
        }
        if self.mode == Mode::Animate
            && !self.anim.selected_keyframes.is_empty()
            && (shortcut(Modifiers::NONE, Key::Delete) || shortcut(Modifiers::NONE, Key::Backspace))
        {
            crate::anim_panel::delete_selected_keyframes(self);
        }
        if shortcut(Modifiers::NONE, Key::Delete) || shortcut(Modifiers::NONE, Key::Backspace) {
            if self.mesh_edit.is_some() {
                self.delete_mesh_selection();
            } else {
                self.delete_selection();
            }
        }
        if shortcut(Modifiers::NONE, Key::Tab) {
            self.toggle_mesh_edit();
        }
        if shortcut(Modifiers::SHIFT, Key::E) {
            self.extrude_selected_faces();
        }
        if self.mesh_edit.is_some() && shortcut(cmd, Key::R) {
            self.loop_cut_selected();
        }
        if self.mesh_edit.is_some() && shortcut(Modifiers::NONE, Key::K) {
            self.knife_selected();
        }
        if self.mode != Mode::Paint {
            if shortcut(Modifiers::NONE, Key::V) {
                self.gizmo.tool = crate::gizmo::Tool::Move;
            }
            if shortcut(Modifiers::NONE, Key::S) {
                self.gizmo.tool = crate::gizmo::Tool::Resize;
            }
            if shortcut(Modifiers::NONE, Key::R) {
                self.gizmo.tool = crate::gizmo::Tool::Rotate;
            }
        }
        if shortcut(Modifiers::NONE, Key::F) {
            self.frame_all();
        }
        if shortcut(Modifiers::NONE, Key::Escape) {
            if self.mesh_edit.is_some() {
                self.toggle_mesh_edit();
            } else {
                self.clear_selection();
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        for path in files {
            match path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("bbmodel") => self.request(PendingAction::Open(path)),
                Some("png") => self.import_texture(&path),
                _ => self.set_status(format!("Unsupported file: {}", path.display())),
            }
        }
    }

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                ui.menu_button("New", |ui| {
                    for (id, name) in NEW_FORMATS {
                        if ui.button(*name).clicked() {
                            self.request(PendingAction::New(id));
                            ui.close();
                        }
                    }
                });
                if ui
                    .add(egui::Button::new("Open…").shortcut_text("Ctrl+O"))
                    .clicked()
                {
                    ui.close();
                    self.open_dialog();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                    .clicked()
                {
                    ui.close();
                    self.save();
                }
                if ui
                    .add(egui::Button::new("Save As…").shortcut_text("Ctrl+Shift+S"))
                    .clicked()
                {
                    ui.close();
                    self.save_as();
                }
                ui.separator();
                ui.menu_button("Export", |ui| {
                    if ui.button("Java Block/Item (.json)…").clicked() {
                        ui.close();
                        self.export("java");
                    }
                    if ui.button("Bedrock Geometry (.geo.json)…").clicked() {
                        ui.close();
                        self.export("bedrock");
                    }
                    if ui
                        .add_enabled(!self.project.animations.is_empty(), egui::Button::new("Bedrock Animations (.animation.json)…"))
                        .clicked()
                    {
                        ui.close();
                        self.export("bedrock_animation");
                    }
                    if ui
                        .add_enabled(
                            !bb_core::controller::load(&self.project).is_empty(),
                            egui::Button::new("Bedrock Animation Controllers (.json)…"),
                        )
                        .clicked()
                    {
                        ui.close();
                        self.export("bedrock_controllers");
                    }
                });
                if ui.button("Import Animations / Controllers…").clicked() {
                    ui.close();
                    self.import_animation_dialog();
                }
                if ui.button("Import Texture…").clicked() {
                    ui.close();
                    self.import_texture_dialog();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.close();
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                let undo = match self.history.undo_label() {
                    Some(l) => format!("Undo {l}"),
                    None => "Undo".into(),
                };
                if ui
                    .add_enabled(
                        self.history.can_undo(),
                        egui::Button::new(undo).shortcut_text("Ctrl+Z"),
                    )
                    .clicked()
                {
                    self.undo();
                    ui.close();
                }
                let redo = match self.history.redo_label() {
                    Some(l) => format!("Redo {l}"),
                    None => "Redo".into(),
                };
                if ui
                    .add_enabled(
                        self.history.can_redo(),
                        egui::Button::new(redo).shortcut_text("Ctrl+Y"),
                    )
                    .clicked()
                {
                    self.redo();
                    ui.close();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Add Cube").shortcut_text("Ctrl+N"))
                    .clicked()
                {
                    self.add_cube();
                    ui.close();
                }
                if ui
                    .add(egui::Button::new("Add Group").shortcut_text("Ctrl+G"))
                    .clicked()
                {
                    self.add_group();
                    ui.close();
                }
                if ui
                    .add_enabled(self.project.is_bone_rig(), egui::Button::new("Add Null Object (IK)"))
                    .on_hover_text("A helper whose animated position drives an IK chain")
                    .clicked()
                {
                    self.add_null_object();
                    ui.close();
                }
                let has_selection = !self.selection.is_empty();
                if ui
                    .add_enabled(
                        has_selection,
                        egui::Button::new("Duplicate").shortcut_text("Ctrl+D"),
                    )
                    .clicked()
                {
                    self.duplicate_selection();
                    ui.close();
                }
                if ui
                    .add_enabled(
                        has_selection,
                        egui::Button::new("Delete").shortcut_text("Del"),
                    )
                    .clicked()
                {
                    self.delete_selection();
                    ui.close();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Select All").shortcut_text("Ctrl+A"))
                    .clicked()
                {
                    self.select_all();
                    ui.close();
                }
            });
            ui.menu_button("Mesh", |ui| {
                ui.menu_button("Add Mesh", |ui| {
                    for (label, prim) in [("Cube", Primitive::Cube), ("Plane", Primitive::Plane), ("Cylinder", Primitive::Cylinder), ("Sphere (low-poly)", Primitive::Sphere), ("Cone", Primitive::Cone)] {
                        if ui.button(label).clicked() {
                            self.add_mesh(prim);
                            ui.close();
                        }
                    }
                });
                let can_edit = self.mesh_edit.is_some()
                    || matches!(self.selection.as_slice(), [one] if self.project.element(*one).is_some_and(|e| e.as_mesh().is_some()));
                let label = if self.mesh_edit.is_some() { "Leave Edit Mode" } else { "Edit Vertices" };
                if ui.add_enabled(can_edit, egui::Button::new(label).shortcut_text("Tab")).clicked() {
                    self.toggle_mesh_edit();
                    ui.close();
                }
                let editing = self.mesh_edit.is_some();
                if ui.add_enabled(editing, egui::Button::new("Extrude Faces").shortcut_text("Shift+E")).clicked() {
                    self.extrude_selected_faces();
                    ui.close();
                }
                                if ui
                    .add_enabled(editing, egui::Button::new("Loop Cut").shortcut_text("Ctrl+R"))
                    .clicked()
                {
                    self.loop_cut_selected();
                    ui.close();
                }
                if ui
                    .add_enabled(editing, egui::Button::new("Knife (connect 2 vertices)").shortcut_text("K"))
                    .clicked()
                {
                    self.knife_selected();
                    ui.close();
                }
                if ui
                    .add_enabled(editing, egui::Button::new("Delete Selection").shortcut_text("Del")).clicked() {
                    self.delete_mesh_selection();
                    ui.close();
                }
                if ui.add_enabled(editing, egui::Button::new("Select All").shortcut_text("Ctrl+A")).clicked() {
                    self.select_all_vertices();
                    ui.close();
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.show_uv_editor, "UV Editor");
                if ui.checkbox(&mut self.show_grid, "Grid").changed() {
                    self.changed();
                }
                if ui
                    .checkbox(&mut self.solid_view, "Solid (no textures)")
                    .changed()
                {
                    self.changed();
                }
                if ui
                    .add(egui::Button::new("Fit to View").shortcut_text("F"))
                    .clicked()
                {
                    self.frame_all();
                    ui.close();
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (mode, label) in [(Mode::Animate, "Animate"), (Mode::Paint, "Paint"), (Mode::Edit, "Edit")] {
                    if ui.selectable_label(self.mode == mode, label).clicked() && self.mode != mode {
                        self.set_mode(mode);
                    }
                }
                ui.separator();
                if self.mode != Mode::Paint {
                    for tool in [crate::gizmo::Tool::Rotate, crate::gizmo::Tool::Resize, crate::gizmo::Tool::Move] {
                        let name = tool.label().split(' ').next().unwrap_or_default();
                        if ui.selectable_label(self.gizmo.tool == tool, name).on_hover_text(tool.label()).clicked() {
                            self.gizmo.tool = tool;
                        }
                    }
                    if self.mesh_edit.is_some() {
                        ui.separator();
                        ui.colored_label(egui::Color32::from_rgb(0xff, 0x9e, 0x33), "Mesh edit");
                    }
                }
            });
            ui.menu_button("Help", |ui| {
                ui.label(format!("Blockrust {}", env!("CARGO_PKG_VERSION")));
                ui.label("A Rust port of Blockbench (GPL-3.0).");
                ui.hyperlink_to("Source code", "https://github.com/ferronatin/Blockrust");
                ui.hyperlink_to("Blockbench", "https://github.com/JannisX11/blockbench");
            });
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(&self.status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("{:.2} ms/frame", self.frame_ms));
                ui.separator();
                ui.weak(format!(
                    "{} elements · {} groups · {} textures · {} selected",
                    self.project.elements.len(),
                    self.project.groups.len(),
                    self.project.textures.len(),
                    self.selection.len()
                ));
                ui.separator();
                ui.weak(&self.project.meta.model_format);
            });
        });
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("unsaved_changes")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.heading("Unsaved changes");
            ui.label("The current project has unsaved changes. Save them first?");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Discard").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.save();
                self.pending = None;
                if !self.history.is_dirty() {
                    self.run(action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.run(action);
            }
            Some(2) => self.pending = None,
            _ => {}
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for BlockrustApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let start = std::time::Instant::now();

        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.history.is_dirty()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(PendingAction::Quit);
        }

        self.handle_dropped_files(&ctx);
        self.reload_if_changed(&ctx);
        self.shortcuts(&ctx);

        egui::Panel::top("menu_bar").show(ui, |ui| self.menu_bar(ui));
        egui::Panel::bottom("status_bar").show(ui, |ui| self.status_bar(ui));
        if self.mode == Mode::Animate {
            crate::anim_panel::tick(self, &ctx);
            crate::controller_panel::tick(self, &ctx);
            egui::Panel::bottom("timeline")
                .resizable(true)
                .default_size(230.0)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .show(ui, |ui| crate::anim_panel::timeline(self, ui));
                });
        }
        if self.show_uv_editor && self.mode != Mode::Animate {
            egui::Panel::bottom("uv_editor")
                .resizable(true)
                .default_size(if self.mode == Mode::Paint {
                    380.0
                } else {
                    260.0
                })
                .show(ui, |ui| crate::uv_panel::show(self, ui));
        }
        egui::Panel::left("outliner")
            .resizable(true)
            .default_size(250.0)
            .show(ui, |ui| crate::outliner_panel::show(self, ui));
        egui::Panel::right("properties")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    match self.mode {
                        Mode::Paint => crate::paint::layers_panel(self, ui),
                        Mode::Animate => crate::anim_panel::properties(self, ui),
                        Mode::Edit => crate::properties_panel::show(self, ui),
                    }
                    ui.add_space(12.0);
                    crate::textures_panel::show(self, ui);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| crate::viewport_panel::show(self, ui, frame));

        crate::paint::end_stroke_if_released(self, &ctx);
        self.confirm_dialog(&ctx);
        self.finish_idle_edit(&ctx);
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(self.title()));
        self.frame_ms = self.frame_ms * 0.9 + start.elapsed().as_secs_f32() * 1000.0 * 0.1;
    }
}

fn file_mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn apply_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        // Blockbench's accent blue.
        let accent = egui::Color32::from_rgb(0x3e, 0x90, 0xff);
        style.visuals.selection.bg_fill = accent.linear_multiply(0.6);
        style.visuals.selection.stroke = egui::Stroke::new(1.0, accent);
        style.visuals.hyperlink_color = accent;
        style.visuals.panel_fill = egui::Color32::from_rgb(0x21, 0x25, 0x2b);
        style.visuals.window_fill = egui::Color32::from_rgb(0x28, 0x2c, 0x34);
        style.visuals.extreme_bg_color = egui::Color32::from_rgb(0x17, 0x19, 0x1d);
        style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    });
}
