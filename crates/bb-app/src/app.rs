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

/// Blockbench's main modes (tabs in the top right).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Edit,
    Paint,
    Animate,
    /// Java block/item display settings (`display` mode).
    Display,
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
    CloseTab(usize),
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
    /// Window chrome, tabs, menus and panels.
    pub shell: crate::shell::ShellState,
    pub plugins: crate::plugins::Plugins,
    pub updater: crate::updater::Updater,
    pub ai: crate::ai_panel::AiPanel,
    /// Display mode: the slot being edited (`thirdperson_righthand`, ...).
    pub display_slot: String,
    /// Viewport area, for screenshots.
    pub viewport_rect: Option<egui::Rect>,
    screenshot_pending: bool,
    screenshot_slot: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<egui::ColorImage>>>>,
}

impl BlockrustApp {
    pub fn new(cc: &eframe::CreationContext<'_>, file: Option<PathBuf>) -> Self {
        crate::theme::install(&cc.egui_ctx);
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
            shell: Default::default(),
            plugins: crate::plugins::Plugins::load(),
            updater: crate::updater::Updater::start(),
            ai: Default::default(),
            display_slot: "thirdperson_righthand".into(),
            viewport_rect: None,
            screenshot_pending: false,
            screenshot_slot: Default::default(),
        };
        app.project = Project::new("free");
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

    /// Swaps in a whole new version of the project (from a plugin or the AI
    /// assistant) as one undo step.
    pub fn replace_project(&mut self, label: &str, new: Project) {
        let before = Aspects {
            elements: self.project.elements.iter().map(|e| e.uuid()).collect(),
            groups: self.project.groups.iter().map(|g| g.uuid).collect(),
            outliner: true,
            textures: true,
            project: true,
            animations: true,
        };
        self.history.edit(&mut self.project, label, before, |p| {
            let added = Aspects {
                elements: new.elements.iter().map(|e| e.uuid()).collect(),
                groups: new.groups.iter().map(|g| g.uuid).collect(),
                ..Default::default()
            };
            let keep = p.name.clone();
            *p = new;
            if p.name.is_empty() {
                p.name = keep;
            }
            ((), added)
        });
        self.after_history_jump();
        self.revision += 1;
        self.textures_revision += 1;
    }

    /// Runs a plugin action as one undo step.
    pub fn run_plugin(&mut self, index: usize, action: &str) {
        let Some(plugin) = self.plugins.list.get(index) else {
            return;
        };
        let json = bb_formats::bbmodel::to_value(&self.project);
        let selected: Vec<String> = self.selection.iter().map(|u| u.to_string()).collect();
        let result = crate::plugins::run(plugin, action, json, &selected).and_then(|(v, log)| {
            bb_formats::bbmodel::parse(&v.to_string())
                .map(|p| (p, log))
                .map_err(|e| format!("{}: {e}", plugin.name))
        });
        let label = plugin
            .actions
            .iter()
            .find(|a| a.id == action)
            .map_or(action.to_owned(), |a| a.name.clone());
        match result {
            Ok((new, log)) => {
                self.replace_project(&label, new);
                let msg = if log.is_empty() {
                    label.clone()
                } else {
                    format!("{label}: {}", log.join("; "))
                };
                self.plugins.message = Some(msg.clone());
                self.set_status(msg);
            }
            Err(e) => {
                self.plugins.message = Some(format!("Erro: {e}"));
                self.set_status(format!("Erro no plugin: {e}"));
            }
        }
    }

    pub fn undo(&mut self) {
        if let Some(label) = self.history.undo(&mut self.project) {
            self.after_history_jump();
            self.set_status(format!("Desfazer: {label}"));
        }
    }

    pub fn redo(&mut self) {
        if let Some(label) = self.history.redo(&mut self.project) {
            self.after_history_jump();
            self.set_status(format!("Refazer: {label}"));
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
        let java = self.project.meta.model_format == "java_block";
        if (mode == Mode::Display && !java) || (mode == Mode::Animate && java) {
            return;
        }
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
            self.set_status("Saiu do modo de edição de malha");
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
            self.set_status("Selecione uma malha para editar os vértices (Tab)");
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
                .set_status("Corte em loop: selecione a aresta que o novo loop deve cruzar");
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
            self.set_status("O corte em loop precisa de quadriláteros dos dois lados da aresta");
        } else {
            self.set_status(format!("Corte em loop: {} vértices novos", new.len()));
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
            return self.set_status("Bisturi: selecione exatamente dois vértices da mesma face");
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
            self.set_status("Bisturi: face dividida em duas");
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
            return self
                .set_status("Selecione faces para extrudar (clique numa face no modo de edição)");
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
        self.set_status("Extrudado 1 unidade: arraste o gizmo para ajustar");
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

    /// New projects and files open in their own tab, so only closing
    /// a tab or quitting can lose unsaved work.
    pub fn request(&mut self, action: PendingAction) {
        match action {
            PendingAction::Quit => match self.first_dirty_tab() {
                Some(i) => {
                    self.activate_tab(i);
                    self.pending = Some(PendingAction::Quit);
                }
                None => self.allow_close = true,
            },
            PendingAction::CloseTab(i) => self.close_tab(i),
            other => self.run(other),
        }
    }

    fn run(&mut self, action: PendingAction) {
        match action {
            PendingAction::New(format) => self.new_project(format),
            PendingAction::Open(path) => self.open_path(&path),
            PendingAction::CloseTab(i) => self.force_close_tab(i),
            PendingAction::Quit => self.allow_close = true,
        }
    }

    pub fn new_project(&mut self, format: &str) {
        self.begin_project_tab();
        self.project = Project::new(format);
        self.path = None;
        self.reset_after_load();
        self.camera = OrbitCamera::default();
        if format == "java_block" {
            self.camera.target = glam::Vec3::new(8.0, 8.0, 8.0);
        }
        self.set_status(format!(
            "Novo projeto: {}",
            crate::shell::format_name(format)
        ));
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
            if !self.on_project_tab() {
                self.set_status("Abra um modelo antes de importar animações");
                return;
            }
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
                // Already open? Switch to that tab.
                if !is_json
                    && let Some(i) = (0..self.shell.tabs.len())
                        .find(|i| self.tab_path(*i).as_deref() == Some(path))
                {
                    self.activate_tab(i);
                    return;
                }
                self.begin_project_tab();
                self.project = project;
                // Imported JSON is not a project file: Save asks for a .bbmodel.
                self.path = (!is_json).then(|| path.to_path_buf());
                self.file_mtime = file_mtime(path);
                self.reset_after_load();
                self.frame_all();
                if !is_json {
                    self.note_recent(path);
                }
                self.set_status(format!(
                    "Aberto {} ({} elementos) em {:.1} ms",
                    path.display(),
                    self.project.elements.len(),
                    start.elapsed().as_secs_f64() * 1000.0
                ));
            }
            Err(e) => self.set_status(format!("Não foi possível abrir {}: {e}", path.display())),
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
                self.set_status(format!(
                    "{n} animação(ões) importada(s) de {}",
                    path.display()
                ));
            }
            Err(e) => self.set_status(format!("Não foi possível importar {}: {e}", path.display())),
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
            Err(e) => self.set_status(format!("Não foi possível importar {}: {e}", path.display())),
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
                "O arquivo mudou no disco, mas há alterações não salvas: não foi recarregado",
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
                self.set_status(format!(
                    "{} recarregado (alterado no disco)",
                    path.display()
                ));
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
            "gltf" => {
                let name = if self.project.name.is_empty() {
                    "model".to_owned()
                } else {
                    self.project.name.clone()
                };
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("glTF binário", &["glb"])
                    .add_filter("glTF", &["gltf"])
                    .set_file_name(format!("{name}.glb"));
                if let Some(dir) = self.project_dir() {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.save_file() {
                    let result = if path.extension().is_some_and(|e| e == "gltf") {
                        std::fs::write(&path, bb_mcp::gltf::to_gltf(&self.project))
                    } else {
                        std::fs::write(&path, bb_mcp::gltf::to_glb(&self.project))
                    };
                    match result {
                        Ok(()) => self.set_status(format!("Exportado: {}", path.display())),
                        Err(e) => {
                            self.set_status(format!("Erro ao exportar {}: {e}", path.display()))
                        }
                    }
                }
                return;
            }
            "obj" => {
                let name = if self.project.name.is_empty() {
                    "model".to_owned()
                } else {
                    self.project.name.clone()
                };
                let mut dialog = rfd::FileDialog::new()
                    .add_filter("Wavefront OBJ", &["obj"])
                    .set_file_name(format!("{name}.obj"));
                if let Some(dir) = self.project_dir() {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.save_file() {
                    match bb_mcp::obj::export(&self.project, &path, self.anim.pose.as_ref()) {
                        Ok(files) => self.set_status(format!("Exportado: {}", files.join(", "))),
                        Err(e) => {
                            self.set_status(format!("Erro ao exportar {}: {e}", path.display()))
                        }
                    }
                }
                return;
            }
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
                Ok(()) => self.set_status(format!("Exportado: {}", path.display())),
                Err(e) => {
                    self.set_status(format!("Não foi possível exportar {}: {e}", path.display()))
                }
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
                self.note_recent(path);
                self.set_status(format!("Salvo em {}", path.display()));
            }
            Err(e) => self.set_status(format!("Não foi possível salvar {}: {e}", path.display())),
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
            Err(e) => {
                return self.set_status(format!("Não foi possível ler {}: {e}", path.display()));
            }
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
        self.set_status(format!("Textura importada: {}", path.display()));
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
        self.set_status("Textura em branco criada: aplique nos cubos e pinte");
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
        if !self.on_project_tab() {
            return "Blockrust".into();
        }
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.project.name.clone());
        let dirty = if self.history.is_dirty() { "*" } else { "" };
        format!("{name}{dirty} - Blockrust")
    }

    fn tab_path(&self, index: usize) -> Option<PathBuf> {
        match self.shell.tabs.get(index) {
            Some(crate::shell::Tab::Project(None)) => self.path.clone(),
            Some(crate::shell::Tab::Project(Some(s))) => s.path.clone(),
            _ => None,
        }
    }

    pub fn rename_node(&mut self, id: Uuid, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if self.project.group(id).is_some() {
            self.history
                .edit(&mut self.project, "Rename", Aspects::groups([id]), |p| {
                    if let Some(g) = p.group_mut(id) {
                        g.name = name.to_owned();
                    }
                    ((), Aspects::default())
                });
        } else {
            self.history
                .edit(&mut self.project, "Rename", Aspects::elements([id]), |p| {
                    match p.element_mut(id) {
                        Some(Element::Cube(c)) => c.name = name.to_owned(),
                        Some(Element::Mesh(m)) => m.name = name.to_owned(),
                        Some(Element::Other(o)) => {
                            o.name = name.to_owned();
                            o.data.insert("name".into(), serde_json::json!(name));
                        }
                        None => {}
                    }
                    ((), Aspects::default())
                });
        }
        self.changed();
    }

    /// "Fotografar modelo": saves a PNG of the viewport.
    pub fn screenshot(&mut self) {
        self.screenshot_pending = true;
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        if self.screenshot_pending {
            self.screenshot_pending = false;
            let slot = self.screenshot_slot.clone();
            let repaint = ctx.clone();
            ctx.request_screenshot(move |image| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(image);
                }
                repaint.request_repaint();
            });
        }
        let image = self.screenshot_slot.lock().ok().and_then(|mut s| s.take());
        let (Some(image), Some(rect)) = (image, self.viewport_rect) else {
            return;
        };
        let ppp = ctx.pixels_per_point();
        let [w, h] = image.resolution();
        let x0 = ((rect.left() * ppp) as usize).min(w);
        let y0 = ((rect.top() * ppp) as usize).min(h);
        let x1 = ((rect.right() * ppp) as usize).min(w);
        let y1 = ((rect.bottom() * ppp) as usize).min(h);
        let mut out = image::RgbaImage::new((x1 - x0) as u32, (y1 - y0) as u32);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = image.pixels()[y * w + x];
                out.put_pixel(
                    (x - x0) as u32,
                    (y - y0) as u32,
                    image::Rgba([c.r(), c.g(), c.b(), 255]),
                );
            }
        }
        let name = if self.project.name.is_empty() {
            "screenshot".to_owned()
        } else {
            self.project.name.clone()
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(format!("{name}.png"));
        if let Some(dir) = self.project_dir() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(path) = dialog.save_file() {
            match out.save(&path) {
                Ok(()) => self.set_status(format!("Captura salva em {}", path.display())),
                Err(e) => self.set_status(format!("Erro ao salvar {}: {e}", path.display())),
            }
        }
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
        if shortcut(cmd, Key::W) && self.on_project_tab() {
            self.close_tab(self.shell.active_tab);
        }
        if shortcut(cmd, Key::Tab) {
            let n = self.shell.tabs.len();
            self.activate_tab((self.shell.active_tab + 1) % n);
        }
        if shortcut(cmd, Key::B) {
            self.shell.sidebars = !self.shell.sidebars;
        }
        if shortcut(cmd, Key::J) {
            self.ai.open = !self.ai.open;
        }
        if !self.on_project_tab() {
            return;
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
        if shortcut(Modifiers::NONE, Key::F2) && self.selection.len() == 1 {
            self.shell.rename = self.selection.first().copied();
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
                Some("bbmodel") | Some("json") => self.request(PendingAction::Open(path)),
                Some("png") => self.import_texture(&path),
                _ => self.set_status(format!("Arquivo não suportado: {}", path.display())),
            }
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else {
            return;
        };
        let name = if self.path.is_some() {
            self.path
                .as_ref()
                .and_then(|p| p.file_stem())
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            self.project.name.clone()
        };
        let choice = crate::shell::dialog(
            ctx,
            "unsaved_changes",
            "Alterações não salvas",
            420.0,
            |ui| {
                ui.label(format!("Deseja salvar as alterações em \"{name}\"?"));
                ui.add_space(12.0);
                let mut choice = None;
                ui.horizontal(|ui| {
                    if crate::shell::button(ui, "Salvar", true).clicked() {
                        choice = Some(0);
                    }
                    if crate::shell::button(ui, "Descartar", false).clicked() {
                        choice = Some(1);
                    }
                    if crate::shell::button(ui, "Cancelar", false).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(2);
                    }
                });
                choice
            },
        )
        .flatten();
        match (choice, action) {
            (Some(0), PendingAction::CloseTab(i)) => {
                self.save();
                self.pending = None;
                if !self.history.is_dirty() {
                    self.force_close_tab(i);
                }
            }
            (Some(1), PendingAction::CloseTab(i)) => {
                self.pending = None;
                self.force_close_tab(i);
            }
            (Some(0), PendingAction::Quit) => {
                self.save();
                self.pending = None;
                if !self.history.is_dirty() {
                    self.history.mark_saved();
                    self.request(PendingAction::Quit);
                }
            }
            (Some(1), PendingAction::Quit) => {
                self.pending = None;
                self.allow_close = true;
            }
            (Some(2), _) => self.pending = None,
            _ => {}
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for BlockrustApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        use crate::theme as t;
        let ctx = ui.ctx().clone();
        let start = std::time::Instant::now();
        self.updater.poll();
        if let Some(p) = self.ai.poll() {
            self.replace_project("Assistente IA", p);
        }
        if self.ai.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.first_dirty_tab().is_some()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request(PendingAction::Quit);
        }

        self.handle_dropped_files(&ctx);
        if self.on_project_tab() {
            self.reload_if_changed(&ctx);
        }
        self.shortcuts(&ctx);
        self.handle_screenshot(&ctx);

        let bar = |color| egui::Frame::new().fill(color);
        egui::Panel::top("title_bar")
            .exact_size(t::MENU_BAR_HEIGHT)
            .frame(bar(t::DARK))
            .show(ui, |ui| crate::shell::title_bar(self, ui));
        egui::Panel::top("tab_bar")
            .exact_size(t::TAB_BAR_HEIGHT)
            .frame(bar(t::DARK))
            .show(ui, |ui| crate::shell::tab_bar(self, ui));

        if !self.on_project_tab() {
            egui::CentralPanel::default()
                .frame(bar(t::UI))
                .show(ui, |ui| crate::start_screen::show(self, ui));
        } else {
            if self.mode == Mode::Animate {
                crate::anim_panel::tick(self, &ctx);
                crate::controller_panel::tick(self, &ctx);
            }
            if self.shell.sidebars {
                egui::Panel::left("left_bar")
                    .resizable(true)
                    .default_size(t::LEFT_BAR_WIDTH)
                    .size_range(220.0..=700.0)
                    .frame(bar(t::UI).inner_margin(egui::Margin {
                        left: 2,
                        ..Default::default()
                    }))
                    .show(ui, |ui| {
                        let panels = crate::shell::left_panels(self.mode);
                        crate::shell::sidebar(self, ui, &panels);
                    });
            }
            egui::Panel::top("tool_bar")
                .exact_size(t::TOOLBAR_HEIGHT)
                .frame(bar(t::UI))
                .show(ui, |ui| crate::shell::tool_bar(self, ui));
            if self.shell.sidebars {
                egui::Panel::right("right_bar")
                    .resizable(true)
                    .default_size(t::RIGHT_BAR_WIDTH)
                    .size_range(220.0..=700.0)
                    .frame(bar(t::UI).inner_margin(egui::Margin {
                        right: 2,
                        ..Default::default()
                    }))
                    .show(ui, |ui| {
                        let panels = crate::shell::right_panels(self.mode);
                        crate::shell::sidebar(self, ui, &panels);
                    });
            }
            egui::Panel::bottom("status_bar")
                .exact_size(t::STATUS_BAR_HEIGHT)
                .frame(bar(t::UI))
                .show(ui, |ui| crate::shell::status_bar(self, ui));
            if self.mode == Mode::Animate {
                egui::Panel::bottom("timeline")
                    .resizable(true)
                    .default_size(260.0)
                    .size_range(120.0..=700.0)
                    .frame(bar(t::UI))
                    .show(ui, |ui| {
                        let def = crate::shell::PanelDef {
                            ids: &["timeline"],
                            height: None,
                        };
                        crate::shell::sidebar(self, ui, std::slice::from_ref(&def));
                    });
            }
            egui::CentralPanel::default()
                .frame(bar(t::UI))
                .show(ui, |ui| {
                    let rect = ui.max_rect();
                    self.viewport_rect = Some(rect);
                    ui.painter().rect_filled(rect, 6.0, t::DARK);
                    crate::viewport_panel::show(self, ui, frame);
                });
        }

        crate::shell::popups(self, &ctx);
        crate::shell::dialogs(self, &ctx);
        crate::shell::window_resize_edges(&ctx);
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
