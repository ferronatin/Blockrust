//! The window shell, laid out like Blockbench 5: title bar with the menus,
//! project tabs, the tool bar with the mode selector, the left and right
//! sidebars made of panels, the status bar, menus and dialogs.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use bb_core::{Project, Uuid};
use bb_history::History;
use bb_render::OrbitCamera;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use crate::app::{BlockrustApp, MeshEdit, Mode, PendingAction};
use crate::theme::{self as t, paint_icon};
use crate::ui_data::{self, MenuEntry, MenuItem, ToolbarEntry, ToolbarItem};

/// The per-project part of the app state, stored while a tab is in the background.
pub struct ProjectTab {
    pub project: Project,
    pub history: History,
    pub path: Option<PathBuf>,
    pub selection: Vec<Uuid>,
    pub camera: OrbitCamera,
    pub mode: Mode,
    pub mesh_edit: Option<MeshEdit>,
    pub uv_view: crate::uv_panel::UvView,
    pub active_texture: Option<Uuid>,
    pub anim: crate::anim_panel::AnimState,
    pub file_mtime: Option<std::time::SystemTime>,
}

impl ProjectTab {
    fn blank() -> ProjectTab {
        ProjectTab {
            project: Project::new("free"),
            history: History::default(),
            path: None,
            selection: Vec::new(),
            camera: OrbitCamera::default(),
            mode: Mode::Edit,
            mesh_edit: None,
            uv_view: Default::default(),
            active_texture: None,
            anim: Default::default(),
            file_mtime: None,
        }
    }
}

pub enum Tab {
    /// The start screen ("Nova aba").
    Start,
    /// A project; `None` while it is the active tab (its state lives in the app).
    Project(Option<Box<ProjectTab>>),
}

#[derive(Clone, Debug)]
pub struct RecentProject {
    pub name: String,
    pub path: PathBuf,
    pub format: String,
}

pub struct ShellState {
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub sidebars: bool,
    /// Open menu: index in the menu bar, then the open submenu at each level.
    open_menu: Option<(usize, Vec<usize>)>,
    menu_bar_items: Vec<Rect>,
    menu_rects: Vec<Rect>,
    /// Popup list of a toolbar select (`id`, anchor).
    open_select: Option<(String, Rect)>,
    /// A context menu (entries, position) and its open submenu path.
    pub context_menu: Option<(Vec<MenuEntry>, Pos2)>,
    context_path: Vec<usize>,
    pub rename: Option<Uuid>,
    rename_text: String,
    pub about: bool,
    /// Selected tab of each panel group (by the group's first panel id).
    panel_tab: HashMap<String, String>,
    folded: HashSet<String>,
    pub start: crate::start_screen::StartState,
    pub recent: Vec<RecentProject>,
}

impl Default for ShellState {
    fn default() -> Self {
        ShellState {
            tabs: vec![Tab::Start],
            active_tab: 0,
            sidebars: true,
            open_menu: None,
            menu_bar_items: Vec::new(),
            menu_rects: Vec::new(),
            open_select: None,
            context_menu: None,
            context_path: Vec::new(),
            rename: None,
            rename_text: String::new(),
            about: false,
            panel_tab: HashMap::new(),
            folded: HashSet::new(),
            start: Default::default(),
            recent: load_recent(),
        }
    }
}

fn recent_file() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("Blockrust").join("recent.json"))
}

fn load_recent() -> Vec<RecentProject> {
    let Some(text) = recent_file().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return Vec::new();
    };
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(RecentProject {
                name: e.get("name")?.as_str()?.to_owned(),
                path: PathBuf::from(e.get("path")?.as_str()?),
                format: e
                    .get("format")
                    .and_then(|f| f.as_str())
                    .unwrap_or("free")
                    .to_owned(),
            })
        })
        .filter(|r| r.path.exists())
        .collect()
}

fn save_recent(list: &[RecentProject]) {
    let Some(file) = recent_file() else { return };
    let v: Vec<serde_json::Value> = list
        .iter()
        .map(|r| serde_json::json!({"name": r.name, "path": r.path.display().to_string(), "format": r.format}))
        .collect();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, serde_json::to_string_pretty(&v).unwrap_or_default());
}

/// Blockbench's icon for a format.
pub fn format_icon(format: &str) -> &'static str {
    match format {
        "java_block" => "icon-format_block",
        "bedrock" | "bedrock_old" => "icon-format_bedrock",
        "bedrock_block" => "icon-format_bedrock_block",
        "modded_entity" => "icon-format_java",
        "optifine_entity" | "optifine_part" => "icon-format_optifine",
        "skin" => "icon-player",
        "image" => "image",
        _ => "icon-format_free",
    }
}

/// Blockbench's (pt-BR) name of a format.
pub fn format_name(format: &str) -> &'static str {
    match format {
        "java_block" => "Bloco/Item Java",
        "bedrock" => "Modelo Bedrock",
        "bedrock_block" => "Bloco Bedrock",
        "bedrock_old" => "Modelo legado para a Bedrock Edition",
        "modded_entity" => "Entidade modificada",
        "optifine_entity" => "Entidade OptiFine",
        "skin" => "Skin do Minecraft",
        "image" => "Imagem",
        _ => "Modelo padrão",
    }
}

// ---------------------------------------------------------------- tabs --

impl BlockrustApp {
    pub fn on_project_tab(&self) -> bool {
        matches!(
            self.shell.tabs.get(self.shell.active_tab),
            Some(Tab::Project(_))
        )
    }

    fn take_state(&mut self) -> ProjectTab {
        let blank = ProjectTab::blank();
        ProjectTab {
            project: std::mem::replace(&mut self.project, blank.project),
            history: std::mem::replace(&mut self.history, blank.history),
            path: self.path.take(),
            selection: std::mem::take(&mut self.selection),
            camera: std::mem::replace(&mut self.camera, blank.camera),
            mode: std::mem::replace(&mut self.mode, Mode::Edit),
            mesh_edit: self.mesh_edit.take(),
            uv_view: std::mem::take(&mut self.uv_view),
            active_texture: self.active_texture.take(),
            anim: std::mem::take(&mut self.anim),
            file_mtime: self.file_mtime.take(),
        }
    }

    fn load_state(&mut self, s: ProjectTab) {
        self.project = s.project;
        self.history = s.history;
        self.path = s.path;
        self.selection = s.selection;
        self.camera = s.camera;
        self.mode = s.mode;
        self.mesh_edit = s.mesh_edit;
        self.uv_view = s.uv_view;
        self.active_texture = s.active_texture;
        self.anim = s.anim;
        self.file_mtime = s.file_mtime;
        self.after_tab_switch();
    }

    fn after_tab_switch(&mut self) {
        self.gizmo = Default::default();
        self.thumbnails = Default::default();
        self.paint.reset_canvases();
        self.textures_changed();
        self.changed();
    }

    /// Moves the active project's state into its tab slot.
    fn stash_active(&mut self) {
        let i = self.shell.active_tab;
        if matches!(self.shell.tabs.get(i), Some(Tab::Project(None))) {
            let state = self.take_state();
            self.shell.tabs[i] = Tab::Project(Some(Box::new(state)));
        }
    }

    pub fn activate_tab(&mut self, index: usize) {
        if index >= self.shell.tabs.len()
            || (index == self.shell.active_tab
                && !matches!(self.shell.tabs[index], Tab::Project(Some(_))))
        {
            return;
        }
        self.stash_active();
        self.shell.active_tab = index;
        let tab = std::mem::replace(&mut self.shell.tabs[index], Tab::Start);
        match tab {
            Tab::Project(Some(state)) => {
                self.shell.tabs[index] = Tab::Project(None);
                self.load_state(*state);
            }
            Tab::Project(None) => self.shell.tabs[index] = Tab::Project(None),
            Tab::Start => {
                self.shell.tabs[index] = Tab::Start;
                self.load_state(ProjectTab::blank());
            }
        }
        self.shell.open_menu = None;
    }

    /// Makes room for a new project: the start tab turns into it, or a new
    /// tab opens next to the current one. The caller fills in the project.
    pub fn begin_project_tab(&mut self) {
        let i = self.shell.active_tab;
        if matches!(self.shell.tabs.get(i), Some(Tab::Start)) {
            self.shell.tabs[i] = Tab::Project(None);
        } else {
            self.stash_active();
            let at = (i + 1).min(self.shell.tabs.len());
            self.shell.tabs.insert(at, Tab::Project(None));
            self.shell.active_tab = at;
        }
        let blank = ProjectTab::blank();
        self.load_state(blank);
    }

    /// Opens a new start screen tab ("+").
    pub fn new_start_tab(&mut self) {
        if let Some(i) = self.shell.tabs.iter().position(|t| matches!(t, Tab::Start)) {
            self.activate_tab(i);
            return;
        }
        self.stash_active();
        self.shell.tabs.push(Tab::Start);
        self.shell.active_tab = self.shell.tabs.len() - 1;
        self.load_state(ProjectTab::blank());
    }

    pub fn tab_dirty(&self, index: usize) -> bool {
        match self.shell.tabs.get(index) {
            Some(Tab::Project(None)) => self.history.is_dirty(),
            Some(Tab::Project(Some(s))) => s.history.is_dirty(),
            _ => false,
        }
    }

    fn tab_info(&self, index: usize) -> (String, String) {
        let (project, path) = match self.shell.tabs.get(index) {
            Some(Tab::Project(None)) => (&self.project, &self.path),
            Some(Tab::Project(Some(s))) => (&s.project, &s.path),
            _ => return ("Nova aba".into(), "home".into()),
        };
        let name = path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if project.name.is_empty() || project.name == "unnamed" {
                    format_name(&project.meta.model_format).to_owned()
                } else {
                    project.name.clone()
                }
            });
        (name, format_icon(&project.meta.model_format).to_owned())
    }

    /// Closes a tab, asking first when it has unsaved changes.
    pub fn close_tab(&mut self, index: usize) {
        if index >= self.shell.tabs.len() {
            return;
        }
        if self.tab_dirty(index) {
            self.activate_tab(index);
            self.pending = Some(PendingAction::CloseTab(index));
            return;
        }
        self.force_close_tab(index);
    }

    pub fn force_close_tab(&mut self, index: usize) {
        if index >= self.shell.tabs.len() {
            return;
        }
        let was_active = index == self.shell.active_tab;
        if was_active {
            // Drop the active state without stashing it.
            self.load_state(ProjectTab::blank());
            self.shell.tabs[index] = Tab::Start;
        }
        self.shell.tabs.remove(index);
        if self.shell.tabs.is_empty() {
            self.shell.tabs.push(Tab::Start);
        }
        if was_active {
            let next = index.saturating_sub(1).min(self.shell.tabs.len() - 1);
            // Force loading even though `active_tab` may already equal `next`.
            self.shell.active_tab = usize::MAX;
            let tab = std::mem::replace(&mut self.shell.tabs[next], Tab::Start);
            self.shell.active_tab = next;
            match tab {
                Tab::Project(Some(s)) => {
                    self.shell.tabs[next] = Tab::Project(None);
                    self.load_state(*s);
                }
                other => {
                    self.shell.tabs[next] = other;
                    self.load_state(ProjectTab::blank());
                }
            }
        } else if index < self.shell.active_tab {
            self.shell.active_tab -= 1;
        }
    }

    /// Any project with unsaved changes, for the quit check.
    pub fn first_dirty_tab(&self) -> Option<usize> {
        (0..self.shell.tabs.len()).find(|i| self.tab_dirty(*i))
    }

    pub fn note_recent(&mut self, path: &std::path::Path) {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let entry = RecentProject {
            name,
            path: path.to_path_buf(),
            format: self.project.meta.model_format.clone(),
        };
        self.shell.recent.retain(|r| r.path != entry.path);
        self.shell.recent.insert(0, entry);
        self.shell.recent.truncate(24);
        save_recent(&self.shell.recent);
    }

    pub fn format_id(&self) -> Option<&str> {
        self.on_project_tab()
            .then_some(self.project.meta.model_format.as_str())
    }

    fn mode_key(&self) -> &'static str {
        match self.mode {
            Mode::Edit => "edit",
            Mode::Paint => "paint",
            Mode::Animate => "animate",
            Mode::Display => "display",
        }
    }
}

// ----------------------------------------------------------- title bar --

pub fn title_bar(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, t::DARK);
    // Window drag area (frameless window).
    let drag = ui.interact(
        rect,
        ui.scope_id().with("title_drag"),
        Sense::click_and_drag(),
    );
    if drag.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if drag.double_clicked() {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
    }

    // Logo + name.
    let mut x = rect.left() + 12.0;
    t::paint_logo(&painter, Pos2::new(x + 10.0, rect.center().y), 18.0);
    x += 28.0;
    let name = painter.layout_no_wrap(
        "Blockrust".into(),
        FontId::new(19.0, t::headline_bold()),
        t::LIGHT,
    );
    painter.galley(
        Pos2::new(x, rect.center().y - name.size().y / 2.0),
        name.clone(),
        t::LIGHT,
    );
    x += name.size().x + 10.0;

    // Menus.
    let menus = ui_data::menus(app.format_id(), app.mode_key());
    app.shell.menu_bar_items.clear();
    for (i, menu) in menus.iter().enumerate() {
        let galley =
            painter.layout_no_wrap(menu.label.clone(), FontId::proportional(16.5), t::TEXT);
        let w = galley.size().x + 16.0;
        let item = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
        let resp = ui.interact(item, ui.scope_id().with(("menu_bar", i)), Sense::click());
        let open = app.shell.open_menu.as_ref().is_some_and(|(m, _)| *m == i);
        if resp.clicked() {
            app.shell.open_menu = if open { None } else { Some((i, Vec::new())) };
        } else if resp.hovered() && app.shell.open_menu.is_some() && !open {
            app.shell.open_menu = Some((i, Vec::new()));
        }
        let open = app.shell.open_menu.as_ref().is_some_and(|(m, _)| *m == i);
        let color = if open {
            painter.rect_filled(item, 0.0, t::ACCENT);
            t::ACCENT_TEXT
        } else if resp.hovered() {
            painter.rect_filled(item, 0.0, t::ELEVATED);
            t::LIGHT
        } else {
            t::TEXT
        };
        painter.galley(
            Pos2::new(x + 8.0, rect.center().y - galley.size().y / 2.0),
            galley,
            color,
        );
        app.shell.menu_bar_items.push(item);
        x += w;
    }

    // Window title in the middle, with the unsaved dot.
    let title = if app.on_project_tab() {
        app.tab_info(app.shell.active_tab).0
    } else {
        "Blockrust".into()
    };
    let galley = painter.layout_no_wrap(title, FontId::proportional(15.0), t::SUBTLE);
    let mut cx = rect.center().x - galley.size().x / 2.0;
    if cx < x + 20.0 {
        cx = x + 20.0;
    }
    if app.on_project_tab() {
        painter.circle_filled(
            Pos2::new(cx - 10.0, rect.center().y),
            4.5,
            if app.history.is_dirty() {
                t::SUBTLE
            } else {
                t::SUBTLE.gamma_multiply(0.55)
            },
        );
    }
    painter.galley(
        Pos2::new(cx, rect.center().y - galley.size().y / 2.0),
        galley,
        t::SUBTLE,
    );

    // Window controls (minimize, maximize, close), like Blockbench on Windows.
    let mut bx = rect.right();
    for (icon, action) in [("close", 2), ("filter_none", 1), ("minimize", 0)] {
        let b = Rect::from_min_size(
            Pos2::new(bx - 46.0, rect.top()),
            Vec2::new(46.0, rect.height()),
        );
        let resp = ui.interact(b, ui.scope_id().with(("win", action)), Sense::click());
        if resp.hovered() {
            painter.rect_filled(
                b,
                0.0,
                if action == 2 {
                    Color32::from_rgb(0xe8, 0x11, 0x23)
                } else {
                    t::ELEVATED
                },
            );
        }
        let icon = if action == 1 && !ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)) {
            "crop_square"
        } else {
            icon
        };
        paint_icon(
            &painter,
            b,
            icon,
            18.0,
            if resp.hovered() { t::LIGHT } else { t::TEXT },
        );
        if resp.clicked() {
            match action {
                0 => ui
                    .ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                1 => {
                    let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
                }
                _ => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        bx -= 46.0;
    }
}

/// Resize handles around the frameless window.
pub fn window_resize_edges(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let screen = ctx.content_rect();
    let m = 5.0;
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("resize_edges"));
    let ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique("resize_edges_ui"),
        egui::UiBuilder::new().layer_id(layer).max_rect(screen),
    );
    use egui::{CursorIcon, ResizeDirection as D};
    let zones = [
        (
            Rect::from_min_max(
                screen.left_top(),
                Pos2::new(screen.right(), screen.top() + m),
            ),
            D::North,
            CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(
                Pos2::new(screen.left(), screen.bottom() - m),
                screen.right_bottom(),
            ),
            D::South,
            CursorIcon::ResizeVertical,
        ),
        (
            Rect::from_min_max(
                screen.left_top(),
                Pos2::new(screen.left() + m, screen.bottom()),
            ),
            D::West,
            CursorIcon::ResizeHorizontal,
        ),
        (
            Rect::from_min_max(
                Pos2::new(screen.right() - m, screen.top()),
                screen.right_bottom(),
            ),
            D::East,
            CursorIcon::ResizeHorizontal,
        ),
        (
            Rect::from_min_size(
                Pos2::new(screen.right() - 2.0 * m, screen.bottom() - 2.0 * m),
                Vec2::splat(2.0 * m),
            ),
            D::SouthEast,
            CursorIcon::ResizeNwSe,
        ),
        (
            Rect::from_min_size(screen.left_top(), Vec2::splat(2.0 * m)),
            D::NorthWest,
            CursorIcon::ResizeNwSe,
        ),
        (
            Rect::from_min_size(
                Pos2::new(screen.right() - 2.0 * m, screen.top()),
                Vec2::splat(2.0 * m),
            ),
            D::NorthEast,
            CursorIcon::ResizeNeSw,
        ),
        (
            Rect::from_min_size(
                Pos2::new(screen.left(), screen.bottom() - 2.0 * m),
                Vec2::splat(2.0 * m),
            ),
            D::SouthWest,
            CursorIcon::ResizeNeSw,
        ),
    ];
    for (i, (r, dir, cursor)) in zones.into_iter().enumerate() {
        let resp = ui.interact(r, egui::Id::unique(("resize_edge", i)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ctx.set_cursor_icon(cursor);
        }
        if resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}

// ---------------------------------------------------------------- menus --

fn checkbox_icon(app: &BlockrustApp, item: &MenuItem) -> String {
    match crate::actions::checked(app, &item.id) {
        Some(true) if item.children.is_none() && !is_tool(&item.id) => "check_box".into(),
        Some(false) if item.children.is_none() && !is_tool(&item.id) => {
            "check_box_outline_blank".into()
        }
        _ => item.icon.clone(),
    }
}

fn is_tool(id: &str) -> bool {
    id.ends_with("_tool")
        || matches!(
            id,
            "eraser" | "color_picker" | "weight_brush" | "copy_brush"
        )
}

fn entry_enabled(app: &BlockrustApp, item: &MenuItem) -> bool {
    match &item.children {
        Some(children) => children
            .iter()
            .any(|c| matches!(c, MenuEntry::Item(i) if entry_enabled(app, i))),
        None => crate::actions::enabled(app, &item.id),
    }
}

/// Draws one menu list; returns the clicked action id.
fn menu_list(
    app: &mut BlockrustApp,
    ctx: &egui::Context,
    entries: &[MenuEntry],
    pos: Pos2,
    level: usize,
    path: &mut Vec<usize>,
    clicked: &mut Option<String>,
) {
    let font = FontId::proportional(15.5);
    let key_font = FontId::proportional(12.5);
    // Measure.
    let mut width: f32 = 145.0;
    let mut height = 0.0;
    ctx.fonts_mut(|f| {
        for e in entries {
            match e {
                MenuEntry::Separator => height += 7.0,
                MenuEntry::Item(item) => {
                    let w = f
                        .layout_no_wrap(item.name.clone(), font.clone(), Color32::BLACK)
                        .size()
                        .x;
                    let k = if item.key.is_empty() {
                        0.0
                    } else {
                        f.layout_no_wrap(item.key.clone(), key_font.clone(), Color32::BLACK)
                            .size()
                            .x
                            + 18.0
                    };
                    let arrow = if item.children.is_some() { 18.0 } else { 0.0 };
                    width = width.max(34.0 + w + k + arrow + 12.0);
                    height += 30.0;
                }
            }
        }
    });
    let screen = ctx.content_rect();
    let mut origin = pos;
    if origin.y + height > screen.bottom() {
        origin.y = (screen.bottom() - height - 4.0).max(screen.top());
    }
    if origin.x + width > screen.right() {
        origin.x = (screen.right() - width - 2.0).max(0.0);
    }
    let rect = Rect::from_min_size(origin, Vec2::new(width, height));
    app.shell.menu_rects.push(rect);
    let mut open_child: Option<(usize, Pos2)> = None;
    egui::Area::new(egui::Id::unique(("menu_popup", level)))
        .order(egui::Order::Foreground)
        .fixed_pos(origin)
        .show(ctx, |ui| {
            let painter = ui.painter();
            painter.add(
                egui::epaint::RectShape::filled(rect, CornerRadius::same(6), t::BRIGHT_UI)
                    .with_blur_width(0.0),
            );
            ui.painter().add(egui::Shape::rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, Color32::from_black_alpha(90)),
                egui::StrokeKind::Outside,
            ));
            let mut y = origin.y;
            let current = path.clone();
            for (i, e) in entries.iter().enumerate() {
                match e {
                    MenuEntry::Separator => {
                        ui.painter().line_segment(
                            [
                                Pos2::new(origin.x + 4.0, y + 3.5),
                                Pos2::new(rect.right() - 4.0, y + 3.5),
                            ],
                            Stroke::new(1.0, Color32::from_rgb(0xc8, 0xc8, 0xd2)),
                        );
                        y += 7.0;
                    }
                    MenuEntry::Item(item) => {
                        let row =
                            Rect::from_min_size(Pos2::new(origin.x, y), Vec2::new(width, 30.0));
                        let resp = ui.interact(
                            row,
                            ui.scope_id().with(("menu_item", level, i)),
                            Sense::click(),
                        );
                        let enabled = entry_enabled(app, item);
                        let is_open = current.get(level) == Some(&i);
                        if resp.hovered() {
                            path.truncate(level);
                            if item.children.is_some() {
                                path.push(i);
                            }
                        }
                        let highlight = (resp.hovered() || is_open) && enabled;
                        let fg = if highlight {
                            ui.painter().rect_filled(
                                row,
                                CornerRadius::same(if i == 0 { 6 } else { 0 }),
                                t::ACCENT,
                            );
                            t::ACCENT_TEXT
                        } else if enabled {
                            t::BRIGHT_UI_TEXT
                        } else {
                            Color32::from_rgb(0x9a, 0x9a, 0xa6)
                        };
                        let icon = checkbox_icon(app, item);
                        if !icon.is_empty() {
                            paint_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    Pos2::new(row.left() + 17.0, row.center().y),
                                    Vec2::splat(20.0),
                                ),
                                &icon,
                                19.0,
                                fg,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(row.left() + 32.0, row.center().y),
                            Align2::LEFT_CENTER,
                            &item.name,
                            font.clone(),
                            fg,
                        );
                        if item.children.is_some() {
                            paint_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    Pos2::new(row.right() - 12.0, row.center().y),
                                    Vec2::splat(16.0),
                                ),
                                "fa-angle-right",
                                17.0,
                                fg,
                            );
                            if is_open {
                                open_child =
                                    Some((i, Pos2::new(row.right() - 2.0, row.top() - 4.0)));
                            }
                        } else if !item.key.is_empty() {
                            ui.painter().text(
                                Pos2::new(row.right() - 8.0, row.center().y + 1.0),
                                Align2::RIGHT_CENTER,
                                &item.key,
                                key_font.clone(),
                                if highlight {
                                    t::ACCENT_TEXT
                                } else {
                                    Color32::from_rgb(0x6c, 0x6c, 0x78)
                                },
                            );
                        }
                        if resp.clicked() && enabled && item.children.is_none() {
                            *clicked = Some(item.id.clone());
                        }
                        y += 30.0;
                    }
                }
            }
        });
    if let Some((i, p)) = open_child
        && let Some(MenuEntry::Item(item)) = entries.get(i)
        && let Some(children) = &item.children
    {
        let children = children.clone();
        menu_list(app, ctx, &children, p, level + 1, path, clicked);
    }
}

/// Open menu bar menus and toolbar selects, drawn above everything.
pub fn popups(app: &mut BlockrustApp, ctx: &egui::Context) {
    app.shell.menu_rects.clear();
    if let Some((m, _)) = app.shell.open_menu.clone() {
        let menus = ui_data::menus(app.format_id(), app.mode_key());
        match (menus.get(m), app.shell.menu_bar_items.get(m)) {
            (Some(menu), Some(anchor)) => {
                let mut clicked = None;
                let items = menu.items.clone();
                let mut path = app
                    .shell
                    .open_menu
                    .as_ref()
                    .map(|(_, p)| p.clone())
                    .unwrap_or_default();
                menu_list(
                    app,
                    ctx,
                    &items,
                    anchor.left_bottom(),
                    0,
                    &mut path,
                    &mut clicked,
                );
                if let Some((m, p)) = &mut app.shell.open_menu {
                    let _ = m;
                    *p = path;
                }
                if let Some(id) = clicked {
                    app.shell.open_menu = None;
                    if !crate::actions::run(app, &id, ctx) {
                        app.set_status(format!("\"{id}\" ainda não está disponível no Blockrust"));
                    }
                }
            }
            _ => app.shell.open_menu = None,
        }
        let pointer = ctx.input(|i| i.pointer.interact_pos());
        let pressed = ctx.input(|i| i.pointer.any_pressed());
        let over = pointer.is_some_and(|p| {
            app.shell.menu_rects.iter().any(|r| r.contains(p))
                || app.shell.menu_bar_items.iter().any(|r| r.contains(p))
        });
        if (pressed && !over) || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            app.shell.open_menu = None;
        }
    }
    if let Some((id, anchor)) = app.shell.open_select.clone() {
        select_popup(app, ctx, &id, anchor);
    }
    if let Some((entries, pos)) = app.shell.context_menu.clone() {
        let before = app.shell.menu_rects.len();
        let mut clicked = None;
        let mut path = std::mem::take(&mut app.shell.context_path);
        menu_list(app, ctx, &entries, pos, 10, &mut path, &mut clicked);
        app.shell.context_path = path;
        let rects = app.shell.menu_rects[before..].to_vec();
        if let Some(id) = clicked {
            app.shell.context_menu = None;
            app.shell.context_path.clear();
            crate::actions::run(app, &id, ctx);
        } else {
            let pressed = ctx.input(|i| i.pointer.any_pressed());
            let pointer = ctx.input(|i| i.pointer.interact_pos());
            let first_frame = ctx.input(|i| i.pointer.any_click());
            if (pressed
                && !first_frame
                && pointer.is_some_and(|p| !rects.iter().any(|r| r.contains(p))))
                || ctx.input(|i| i.key_pressed(egui::Key::Escape))
            {
                app.shell.context_menu = None;
                app.shell.context_path.clear();
            }
        }
    }
}

/// The "Adicionar elemento" menu.
pub fn add_element_menu() -> Vec<MenuEntry> {
    let item = |id: &str, name: &str, icon: &str| {
        MenuEntry::Item(MenuItem {
            id: id.into(),
            name: name.into(),
            icon: icon.into(),
            key: String::new(),
            children: None,
        })
    };
    vec![
        item("add_cube", "Cubo", "fa-cube"),
        MenuEntry::Item(MenuItem {
            id: "add_mesh".into(),
            name: "Malha".into(),
            icon: "fa-gem".into(),
            key: String::new(),
            children: Some(vec![
                item("add_mesh_cube", "Cubo", "fa-cube"),
                item("add_mesh_plane", "Plano", "crop_square"),
                item("add_mesh_cylinder", "Cilindro", "fa-database"),
                item("add_mesh_sphere", "Esfera", "fa-circle"),
                item("add_mesh_cone", "Cone", "change_history"),
            ]),
        }),
        item("add_null_object", "Objeto nulo", "fa-circle"),
        MenuEntry::Separator,
        item("add_group", "Grupo", "create_new_folder"),
    ]
}

// --------------------------------------------------------------- tab bar --

pub fn tab_bar(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, t::DARK);
    let mut x = rect.left() + 8.0;
    let n = app.shell.tabs.len();
    let mut activate = None;
    let mut close = None;
    for i in 0..n {
        let (name, icon) = app.tab_info(i);
        let w = 240.0;
        let tab = Rect::from_min_size(
            Pos2::new(x, rect.top() + 2.0),
            Vec2::new(w, rect.height() - 2.0),
        );
        let resp = ui.interact(tab, ui.scope_id().with(("tab", i)), Sense::click());
        let selected = i == app.shell.active_tab;
        let r = CornerRadius {
            nw: 8,
            ne: 8,
            sw: 0,
            se: 0,
        };
        let fg = if selected {
            painter.rect_filled(tab, r, t::UI);
            // Concave corners joining the tab to the panel below.
            for (cx, flip) in [(tab.left(), -1.0), (tab.right(), 1.0)] {
                let c = Pos2::new(cx + flip * 8.0, tab.bottom() - 8.0);
                let pts: Vec<Pos2> = (0..=8)
                    .map(|k| {
                        let a = std::f32::consts::FRAC_PI_2 * k as f32 / 8.0;
                        Pos2::new(c.x - flip * 8.0 * a.cos(), c.y + 8.0 * a.sin())
                    })
                    .chain([Pos2::new(cx, tab.bottom())])
                    .collect();
                let mut poly = pts;
                poly.push(Pos2::new(cx, tab.bottom() - 8.0));
                painter.add(egui::Shape::convex_polygon(poly, t::UI, Stroke::NONE));
            }
            t::TEXT
        } else if resp.hovered() {
            painter.rect_filled(tab, r, t::BACK);
            t::LIGHT
        } else {
            t::TEXT
        };
        paint_icon(
            &painter,
            Rect::from_center_size(
                Pos2::new(tab.left() + 17.0, tab.center().y),
                Vec2::splat(20.0),
            ),
            &icon,
            20.0,
            fg,
        );
        painter.text(
            Pos2::new(tab.left() + 32.0, tab.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(15.0),
            fg,
        );
        // Close button, or the unsaved dot (which turns into the button on hover).
        let close_rect = Rect::from_center_size(
            Pos2::new(tab.right() - 16.0, tab.center().y),
            Vec2::splat(22.0),
        );
        let close_resp = ui.interact(
            close_rect,
            ui.scope_id().with(("tab_close", i)),
            Sense::click(),
        );
        let dirty = app.tab_dirty(i);
        if dirty && !close_resp.hovered() {
            painter.circle_filled(close_rect.center(), 4.0, fg);
        } else {
            if close_resp.hovered() {
                painter.rect_filled(close_rect, 4.0, t::BUTTON);
            }
            paint_icon(
                &painter,
                close_rect,
                "clear",
                19.0,
                if close_resp.hovered() { t::LIGHT } else { fg },
            );
        }
        if close_resp.clicked() {
            close = Some(i);
        } else if resp.clicked() || resp.middle_clicked() {
            if resp.middle_clicked() {
                close = Some(i);
            } else {
                activate = Some(i);
            }
        }
        x += w + 2.0;
    }
    if app.on_project_tab() {
        let plus = Rect::from_center_size(
            Pos2::new(x + 16.0, rect.center().y + 1.0),
            Vec2::splat(28.0),
        );
        let resp = ui.interact(plus, ui.scope_id().with("tab_plus"), Sense::click());
        if resp.hovered() {
            painter.rect_filled(plus, 5.0, t::BACK);
        }
        paint_icon(&painter, plus, "add", 22.0, t::TEXT);
        if resp.clicked() {
            app.new_start_tab();
        }
        resp.on_hover_text("Nova aba");
    }
    if let Some(i) = close {
        app.close_tab(i);
    } else if let Some(i) = activate {
        app.activate_tab(i);
    }
}

// --------------------------------------------------------------- toolbars --

/// A toolbar icon button (Blockbench `.tool`: 36×30, icon 22px).
pub fn tool_button(
    ui: &mut egui::Ui,
    icon: &str,
    tooltip: &str,
    selected: bool,
    enabled: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(36.0, 30.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let painter = ui.painter();
    let fg = if selected {
        painter.rect_filled(rect.shrink2(Vec2::new(1.0, 0.0)), 4.0, t::ACCENT);
        t::ACCENT_TEXT
    } else if resp.hovered() && enabled {
        painter.rect_filled(rect.shrink2(Vec2::new(1.0, 0.0)), 4.0, t::SELECTED);
        t::LIGHT
    } else if enabled {
        t::TEXT
    } else {
        t::SUBTLE.gamma_multiply(0.6)
    };
    paint_icon(painter, rect, icon, 22.0, fg);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// The "⋮" toolbar menu handle.
fn toolbar_handle(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, 30.0), Sense::hover());
    paint_icon(ui.painter(), rect, "more_vert", 18.0, t::SUBTLE);
}

/// Value of a toolbar select (Blockbench `BarSelect`).
fn select_value(app: &BlockrustApp, item: &ToolbarItem) -> String {
    match item.id.as_str() {
        "brush_shape" => match app.paint.shape {
            bb_texture::BrushShape::Square => "square".into(),
            bb_texture::BrushShape::Round => "circle".into(),
        },
        "view_mode" if app.solid_view => "solid".into(),
        _ => item.value.clone(),
    }
}

fn select_set(app: &mut BlockrustApp, id: &str, value: &str) {
    match (id, value) {
        ("brush_shape", "square") => app.paint.shape = bb_texture::BrushShape::Square,
        ("brush_shape", "circle") => app.paint.shape = bb_texture::BrushShape::Round,
        ("view_mode", v) => {
            app.solid_view = v == "solid";
            app.changed();
        }
        _ => {}
    }
}

fn select_popup(app: &mut BlockrustApp, ctx: &egui::Context, id: &str, anchor: Rect) {
    let item = find_toolbar_item(app, id);
    let Some(item) = item else {
        app.shell.open_select = None;
        return;
    };
    let height = item.options.len() as f32 * 28.0;
    let rect = Rect::from_min_size(
        anchor.left_bottom() + Vec2::new(0.0, 2.0),
        Vec2::new(anchor.width().max(150.0), height),
    );
    let mut chosen = None;
    egui::Area::new(egui::Id::unique("select_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.painter().rect_filled(rect, 6.0, t::BRIGHT_UI);
            let current = select_value(app, &item);
            for (i, (value, label)) in item.options.iter().enumerate() {
                let row = Rect::from_min_size(
                    rect.min + Vec2::new(0.0, i as f32 * 28.0),
                    Vec2::new(rect.width(), 28.0),
                );
                let resp = ui.interact(row, ui.scope_id().with(("opt", i)), Sense::click());
                let fg = if resp.hovered() {
                    ui.painter().rect_filled(row, 0.0, t::ACCENT);
                    t::ACCENT_TEXT
                } else {
                    t::BRIGHT_UI_TEXT
                };
                let icon = if *value == current {
                    "radio_button_checked"
                } else {
                    "radio_button_unchecked"
                };
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(row.left() + 16.0, row.center().y),
                        Vec2::splat(18.0),
                    ),
                    icon,
                    17.0,
                    fg,
                );
                ui.painter().text(
                    Pos2::new(row.left() + 32.0, row.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(15.0),
                    fg,
                );
                if resp.clicked() {
                    chosen = Some(value.clone());
                }
            }
        });
    if let Some(v) = chosen {
        select_set(app, id, &v);
        app.shell.open_select = None;
    } else if ctx.input(|i| i.pointer.any_pressed())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| !rect.contains(p) && !anchor.contains(p))
    {
        app.shell.open_select = None;
    }
}

fn find_toolbar_item(app: &BlockrustApp, id: &str) -> Option<ToolbarItem> {
    let format = app.format_id().unwrap_or("bedrock");
    for bar in [
        "main_tools",
        "brush",
        "tools",
        "timeline",
        "uv_editor",
        "outliner",
        "texturelist",
        "animations",
    ] {
        for e in ui_data::toolbar(format, app.mode_key(), bar) {
            if let ToolbarEntry::Item(item) = e
                && item.id == id
            {
                return Some(item.clone());
            }
        }
    }
    None
}

/// Numeric slider of the brush toolbar (`slider_brush_size`, ...).
fn numslider(app: &mut BlockrustApp, ui: &mut egui::Ui, item: &ToolbarItem) {
    let width = 72.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click_and_drag());
    let (mut value, min, max, step): (f64, f64, f64, f64) = match item.id.as_str() {
        "slider_brush_size" => (app.paint.size as f64, 1.0, 64.0, 0.2),
        "slider_brush_opacity" => ((app.paint.opacity * 255.0).round() as f64, 0.0, 255.0, 1.0),
        "slider_brush_softness" => ((app.paint.softness * 100.0).round() as f64, 0.0, 100.0, 0.5),
        "slider_animation_speed" => (100.0, 0.0, 1000.0, 1.0),
        _ => (0.0, 0.0, 0.0, 0.0),
    };
    let painter = ui.painter();
    painter.rect_filled(
        rect.shrink2(Vec2::new(1.0, 0.0)),
        0.0,
        if resp.hovered() { t::ELEVATED } else { t::BACK },
    );
    if max > min {
        // Blockbench draws the value as a bar along the bottom edge.
        let frac = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
        let bar = Rect::from_min_size(
            Pos2::new(rect.left() + 1.0, rect.bottom() - 2.0),
            Vec2::new((rect.width() - 2.0) * frac, 2.0),
        );
        painter.rect_filled(bar, 0.0, t::ACCENT);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        bb_core::animation::format_number(value),
        FontId::proportional(15.0),
        t::TEXT,
    );
    let resp = resp.on_hover_text(&item.name);
    if resp.dragged() && max > min {
        value = (value + resp.drag_delta().x as f64 * step).clamp(min, max);
        match item.id.as_str() {
            "slider_brush_size" => app.paint.size = value.round() as u32,
            "slider_brush_opacity" => app.paint.opacity = (value / 255.0) as f32,
            "slider_brush_softness" => app.paint.softness = (value / 100.0) as f32,
            _ => {}
        }
    }
}

/// Draws a Blockbench toolbar from its generated definition.
pub fn toolbar(app: &mut BlockrustApp, ui: &mut egui::Ui, bar: &str) {
    let format = app.format_id().unwrap_or("bedrock").to_owned();
    let entries = ui_data::toolbar(&format, app.mode_key(), bar).to_vec();
    for e in &entries {
        match e {
            ToolbarEntry::Separator => {
                let (r, _) = ui.allocate_exact_size(Vec2::new(9.0, 30.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(r.center().x, r.top() + 6.0),
                        Pos2::new(r.center().x, r.bottom() - 6.0),
                    ],
                    Stroke::new(1.0, t::BUTTON),
                );
            }
            ToolbarEntry::Spacer => {
                let w = (ui.available_width() - toolbar_tail_width(&entries)).max(0.0);
                ui.add_space(w);
            }
            ToolbarEntry::Item(item) => toolbar_item(app, ui, item),
        }
    }
    toolbar_handle(ui);
}

fn toolbar_tail_width(entries: &[ToolbarEntry]) -> f32 {
    let mut after = false;
    let mut w = 14.0;
    for e in entries {
        match e {
            ToolbarEntry::Spacer => after = true,
            ToolbarEntry::Item(i) if after => {
                w += if i.kind == "bar_text" { 46.0 } else { 38.0 };
            }
            _ => {}
        }
    }
    w
}

fn toolbar_item(app: &mut BlockrustApp, ui: &mut egui::Ui, item: &ToolbarItem) {
    let tip = if item.key.is_empty() {
        item.name.clone()
    } else {
        format!("{} ({})", item.name, item.key)
    };
    match item.kind.as_str() {
        "select" => {
            let current = select_value(app, item);
            let label = item
                .options
                .iter()
                .find(|(v, _)| *v == current)
                .map(|(_, l)| l.clone())
                .or_else(|| item.options.first().map(|(_, l)| l.clone()))
                .unwrap_or_default();
            let galley = ui
                .painter()
                .layout_no_wrap(label, FontId::proportional(15.0), t::TEXT);
            let w = galley.size().x + 30.0;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
            ui.painter().rect_filled(
                rect.shrink2(Vec2::new(1.0, 0.0)),
                4.0,
                if resp.hovered() {
                    t::SELECTED
                } else {
                    t::ELEVATED
                },
            );
            ui.painter().galley(
                Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0),
                galley,
                t::TEXT,
            );
            paint_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(rect.right() - 12.0, rect.center().y),
                    Vec2::splat(14.0),
                ),
                "fa-caret-down",
                15.0,
                t::TEXT,
            );
            if resp.on_hover_text(&item.name).clicked() {
                app.shell.open_select = Some((item.id.clone(), rect));
            }
        }
        "numslider" | "slider" => numslider(app, ui, item),
        "bar_text" => {
            let text = match item.id.as_str() {
                "cube_counter" => {
                    let total = app.project.elements.len();
                    format!("{} / {}", app.selected_elements().len(), total)
                }
                _ => String::new(),
            };
            let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 30.0), Sense::hover());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(14.0),
                t::TEXT,
            );
        }
        "color" => {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(30.0, 30.0), Sense::click());
            ui.painter()
                .rect_filled(rect.shrink(4.0), 3.0, app.paint.color);
            resp.on_hover_text(&item.name);
        }
        _ => {
            let enabled = crate::actions::enabled(app, &item.id);
            let selected = crate::actions::checked(app, &item.id).unwrap_or(false);
            let icon = if item.icon.is_empty() {
                "fiber_manual_record"
            } else {
                &item.icon
            };
            if tool_button(ui, icon, &tip, selected, enabled).clicked() {
                let ctx = ui.ctx().clone();
                crate::actions::run(app, &item.id, &ctx);
            }
        }
    }
}

/// The tool bar above the viewport, with the mode selector on the right.
pub fn tool_bar(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, t::UI);
    let modes: Vec<(Mode, &str, &str)> = {
        let mut m = vec![
            (Mode::Edit, "Editar", "deployed_code"),
            (Mode::Paint, "Pintar", "fa-paint-brush"),
        ];
        // Like Blockbench: Java blocks have display settings but no animations.
        if app.project.meta.model_format == "java_block" {
            m.push((Mode::Display, "Exibição", "tune"));
        } else {
            m.push((Mode::Animate, "Animar", "movie"));
        }
        m
    };
    // Mode selector width.
    let mut mode_w = 6.0;
    let font = FontId::proportional(17.0);
    let galleys: Vec<_> = modes
        .iter()
        .map(|(_, label, _)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), font.clone(), t::TEXT)
        })
        .collect();
    for g in &galleys {
        mode_w += g.size().x + 14.0 + 26.0;
    }
    let tools_rect = Rect::from_min_max(
        rect.min + Vec2::new(4.0, 5.0),
        Pos2::new(rect.right() - mode_w, rect.bottom() - 5.0),
    );
    let mut tools_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tools_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    tools_ui.spacing_mut().item_spacing.x = 0.0;
    tools_ui.set_clip_rect(tools_rect);
    toolbar(app, &mut tools_ui, "tools");
    let extra = if app.mode == Mode::Paint {
        "brush"
    } else {
        "main_tools"
    };
    toolbar(app, &mut tools_ui, extra);

    // Mode selector.
    let mut x = rect.right() - mode_w + 4.0;
    for ((mode, _, icon), galley) in modes.iter().zip(galleys) {
        let w = galley.size().x + 14.0 + 26.0;
        let r = Rect::from_min_size(Pos2::new(x, rect.center().y - 15.0), Vec2::new(w, 30.0));
        let resp = ui.interact(r, ui.scope_id().with(("mode", *mode as u8)), Sense::click());
        let selected = app.mode == *mode;
        let (fg, icon_color) = if selected {
            ui.painter().rect_filled(r, 5.0, t::ACCENT);
            ui.painter().rect_stroke(
                r.shrink(0.5),
                5.0,
                Stroke::new(1.0, Color32::from_white_alpha(48)),
                egui::StrokeKind::Inside,
            );
            (t::ACCENT_TEXT, t::ACCENT_TEXT)
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 5.0, t::ELEVATED);
            (t::LIGHT, t::ACCENT)
        } else {
            (t::TEXT, t::ACCENT)
        };
        paint_icon(
            ui.painter(),
            Rect::from_center_size(Pos2::new(r.left() + 17.0, r.center().y), Vec2::splat(22.0)),
            icon,
            21.0,
            icon_color,
        );
        ui.painter().galley(
            Pos2::new(r.left() + 30.0, r.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
        if resp.clicked() && !selected {
            app.set_mode(*mode);
        }
        x += w;
    }
}

// --------------------------------------------------------------- panels --

/// One panel of a sidebar, possibly with tabs (`Transformar | Elemento`).
pub struct PanelDef {
    pub ids: &'static [&'static str],
    /// Height including the header; `None` fills the remaining space.
    pub height: Option<f32>,
}

fn panel_title(id: &str, mode: Mode) -> &'static str {
    match id {
        "uv" if mode == Mode::Paint => "Pintar",
        "uv" => "UV",
        "textures" => "Texturas",
        "layers" => "Camadas",
        "transform" => "Transformar",
        "element" => "Elemento",
        "outliner" => "Organizador",
        "color" => "Cor",
        "palette" => "Paleta",
        "animations" => "Animações",
        "keyframe" => "Quadro",
        "variable_placeholders" => "Preenchedores de Espaço de Variáveis",
        "bone" => "Osso",
        "timeline" => "Linha do tempo",
        "display" => "Padrão",
        _ => "",
    }
}

pub fn left_panels(mode: Mode) -> Vec<PanelDef> {
    match mode {
        Mode::Edit => vec![
            PanelDef {
                ids: &["uv"],
                height: Some(426.0),
            },
            PanelDef {
                ids: &["textures"],
                height: None,
            },
        ],
        Mode::Paint => vec![
            PanelDef {
                ids: &["uv"],
                height: Some(396.0),
            },
            PanelDef {
                ids: &["textures", "layers"],
                height: None,
            },
        ],
        Mode::Animate => vec![
            PanelDef {
                ids: &["animations"],
                height: Some(342.0),
            },
            PanelDef {
                ids: &["keyframe"],
                height: Some(150.0),
            },
            PanelDef {
                ids: &["variable_placeholders"],
                height: None,
            },
        ],
        Mode::Display => vec![PanelDef {
            ids: &["display"],
            height: None,
        }],
    }
}

pub fn right_panels(mode: Mode) -> Vec<PanelDef> {
    match mode {
        Mode::Edit => vec![
            PanelDef {
                ids: &["transform", "element"],
                height: Some(244.0),
            },
            PanelDef {
                ids: &["outliner"],
                height: None,
            },
        ],
        Mode::Paint => vec![
            PanelDef {
                ids: &["color", "palette"],
                height: Some(372.0),
            },
            PanelDef {
                ids: &["outliner"],
                height: None,
            },
        ],
        Mode::Animate => vec![
            PanelDef {
                ids: &["bone"],
                height: Some(90.0),
            },
            PanelDef {
                ids: &["outliner"],
                height: None,
            },
        ],
        Mode::Display => vec![PanelDef {
            ids: &["outliner"],
            height: None,
        }],
    }
}

/// Lays out the panels of a sidebar from top to bottom.
pub fn sidebar(app: &mut BlockrustApp, ui: &mut egui::Ui, panels: &[PanelDef]) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t::UI);
    let fixed: f32 = panels
        .iter()
        .map(|p| {
            if app.shell.folded.contains(p.ids[0]) {
                t::PANEL_HEADER_HEIGHT
            } else {
                p.height.unwrap_or(0.0)
            }
        })
        .sum();
    let fills = panels
        .iter()
        .filter(|p| p.height.is_none() && !app.shell.folded.contains(p.ids[0]))
        .count()
        .max(1);
    let fill = ((full.height() - fixed) / fills as f32).max(t::PANEL_HEADER_HEIGHT);
    let mut y = full.top();
    for p in panels {
        let folded = app.shell.folded.contains(p.ids[0]);
        let h = if folded {
            t::PANEL_HEADER_HEIGHT
        } else {
            p.height.unwrap_or(fill)
        };
        let rect = Rect::from_min_size(
            Pos2::new(full.left(), y),
            Vec2::new(full.width(), h.min(full.bottom() - y)),
        );
        if rect.height() > 4.0 {
            panel(app, ui, p, rect);
        }
        y += h;
    }
    // Keep the sidebar at its width (the panels paint instead of allocating).
    ui.allocate_rect(full, Sense::hover());
}

fn panel(app: &mut BlockrustApp, ui: &mut egui::Ui, def: &PanelDef, rect: Rect) {
    let mode = app.mode;
    let group = def.ids[0].to_owned();
    let selected = app
        .shell
        .panel_tab
        .get(&group)
        .cloned()
        .filter(|s| def.ids.contains(&s.as_str()))
        .unwrap_or_else(|| group.clone());
    let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), t::PANEL_HEADER_HEIGHT));
    let painter = ui.painter_at(rect);
    // Header: tab handles (uppercase titles), ⋮ on the selected one.
    let mut x = header.left();
    let font = FontId::proportional(16.5);
    for id in def.ids {
        let title = panel_title(id, mode).to_uppercase();
        let galley = painter.layout_no_wrap(title, font.clone(), t::SUBTLE);
        let is_sel = *id == selected;
        let w = galley.size().x + 20.0 + if is_sel { 14.0 } else { 0.0 };
        let handle = Rect::from_min_size(Pos2::new(x, header.top()), Vec2::new(w, header.height()));
        let resp = ui.interact(
            handle,
            ui.scope_id().with(("panel_tab", *id)),
            Sense::click(),
        );
        if def.ids.len() > 1 && is_sel {
            painter.rect_filled(
                handle,
                CornerRadius {
                    nw: 5,
                    ne: 5,
                    sw: 0,
                    se: 0,
                },
                t::UI,
            );
        }
        // Tabs of a panel group light up when selected; single titles on hover.
        let color = if (def.ids.len() > 1 && is_sel) || resp.hovered() {
            t::TEXT
        } else {
            t::SUBTLE
        };
        painter.galley(
            Pos2::new(
                handle.left() + 10.0,
                handle.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
        if is_sel {
            paint_icon(
                &painter,
                Rect::from_center_size(
                    Pos2::new(handle.right() - 12.0, handle.center().y),
                    Vec2::new(10.0, 20.0),
                ),
                "more_vert",
                18.0,
                t::SUBTLE,
            );
        }
        if resp.clicked() {
            if app.shell.folded.contains(&group) {
                app.shell.folded.remove(&group);
            }
            app.shell.panel_tab.insert(group.clone(), (*id).to_owned());
        }
        x += w;
    }
    // Header extras (UV size, ...) and the fold chevron.
    let chevron = Rect::from_center_size(
        Pos2::new(header.right() - 14.0, header.center().y),
        Vec2::splat(24.0),
    );
    let resp = ui.interact(
        chevron,
        ui.scope_id().with(("fold", group.as_str())),
        Sense::click(),
    );
    let folded = app.shell.folded.contains(&group);
    paint_icon(
        &painter,
        chevron,
        if folded {
            "chevron_left"
        } else {
            "expand_more"
        },
        22.0,
        if resp.hovered() { t::LIGHT } else { t::SUBTLE },
    );
    if resp.clicked() {
        if folded {
            app.shell.folded.remove(&group);
        } else {
            app.shell.folded.insert(group.clone());
        }
    }
    if folded {
        return;
    }
    if selected == "uv" {
        let (uw, uh) = app.project.uv_size(crate::uv_panel::active_texture(app));
        painter.text(
            Pos2::new(header.right() - 104.0, header.center().y),
            Align2::RIGHT_CENTER,
            format!("{uw} × {uh}"),
            FontId::proportional(15.0),
            t::TEXT,
        );
        let fit = Rect::from_center_size(
            Pos2::new(header.right() - 66.0, header.center().y),
            Vec2::new(30.0, 28.0),
        );
        let fr = ui.interact(fit, ui.scope_id().with("uv_fit"), Sense::click());
        if fr.hovered() {
            painter.rect_filled(fit, 4.0, t::SELECTED);
        }
        paint_icon(&painter, fit, "fullscreen", 22.0, t::TEXT);
        if fr.on_hover_text("Ajustar à tela").clicked() {
            app.uv_view.zoom = 1.0;
            app.uv_view.pan = Vec2::ZERO;
        }
        paint_icon(
            &painter,
            Rect::from_center_size(
                Pos2::new(header.right() - 40.0, header.center().y),
                Vec2::splat(20.0),
            ),
            "expand_more",
            20.0,
            t::TEXT,
        );
    }
    let body = Rect::from_min_max(Pos2::new(rect.left(), header.bottom()), rect.max);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(body)
            .id_salt(("panel_body", group.as_str()))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(body.intersect(ui.clip_rect()));
    crate::panels::show(app, &mut child, &selected);
}

// ----------------------------------------------------------- status bar --

pub fn status_bar(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0.0, t::UI);
    let left = Rect::from_center_size(
        Pos2::new(rect.left() + 11.0, rect.center().y),
        Vec2::new(20.0, 22.0),
    );
    let lr = ui.interact(left, ui.scope_id().with("status_left"), Sense::click());
    paint_icon(&painter, left, "chevron_left", 20.0, t::TEXT);
    if lr.on_hover_text("Ativar barras laterais").clicked() {
        app.shell.sidebars = !app.shell.sidebars;
    }
    paint_icon(
        &painter,
        Rect::from_center_size(
            Pos2::new(rect.left() + 38.0, rect.center().y),
            Vec2::splat(22.0),
        ),
        format_icon(&app.project.meta.model_format),
        20.0,
        t::TEXT,
    );
    // Status message (Blockbench shows tool hints here).
    painter.text(
        Pos2::new(rect.left() + 60.0, rect.center().y),
        Align2::LEFT_CENTER,
        &app.status,
        FontId::proportional(14.0),
        t::SUBTLE,
    );
    // A newer release is out: a link on the right of the status bar.
    if let Some((tag, url)) = app.updater.latest.clone() {
        let text = format!("Nova versão {tag} disponível");
        let galley = painter.layout_no_wrap(text, FontId::proportional(14.0), t::ACCENT);
        let r = Rect::from_min_size(
            Pos2::new(
                rect.right() - 150.0 - galley.size().x,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley.size(),
        );
        let resp = ui
            .interact(r, ui.scope_id().with("update_link"), Sense::click())
            .on_hover_text(&url);
        let color = if resp.hovered() { t::LIGHT } else { t::ACCENT };
        painter.galley(r.min, galley, color);
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
    let right = Rect::from_center_size(
        Pos2::new(rect.right() - 11.0, rect.center().y),
        Vec2::new(20.0, 22.0),
    );
    let rr = ui.interact(right, ui.scope_id().with("status_right"), Sense::click());
    paint_icon(&painter, right, "chevron_right", 20.0, t::TEXT);
    if rr.clicked() {
        app.shell.sidebars = !app.shell.sidebars;
    }
    let fps = if app.frame_ms > 0.0 {
        (1000.0 / app.frame_ms.max(1.0)).min(999.0)
    } else {
        0.0
    };
    painter.text(
        Pos2::new(rect.right() - 28.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{fps:.0} FPS"),
        FontId::proportional(14.0),
        t::TEXT,
    );
    // Paint mode hints, like Blockbench.
    if app.mode == Mode::Paint {
        let mut hx = rect.right() - 100.0;
        for (key, hint) in [("Alt", "Seletor de cores"), ("Shift", "Desenhar linha")] {
            let g = painter.layout_no_wrap(hint.into(), FontId::proportional(14.0), t::SUBTLE);
            hx -= g.size().x;
            painter.galley(
                Pos2::new(hx, rect.center().y - g.size().y / 2.0),
                g,
                t::SUBTLE,
            );
            let kg = painter.layout_no_wrap(key.into(), FontId::proportional(13.5), t::TEXT);
            let kr = Rect::from_min_size(
                Pos2::new(hx - kg.size().x - 10.0, rect.top() + 3.0),
                Vec2::new(kg.size().x + 8.0, rect.height() - 6.0),
            );
            painter.rect_filled(kr, 3.0, t::BUTTON);
            painter.galley(
                Pos2::new(kr.left() + 4.0, rect.center().y - kg.size().y / 2.0),
                kg,
                t::TEXT,
            );
            hx = kr.left() - 26.0;
        }
    }
}

// --------------------------------------------------------------- dialogs --

/// A Blockbench-style dialog frame: title bar, content, buttons.
pub fn dialog<R>(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let mut out = None;
    let screen = ctx.content_rect();
    // Dimmed background.
    egui::Area::new(egui::Id::unique((id, "dim")))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(100));
            ui.allocate_rect(screen, Sense::click());
        });
    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(t::UI)
                .corner_radius(6)
                .shadow(egui::Shadow {
                    offset: [0, 4],
                    blur: 16,
                    spread: 0,
                    color: Color32::from_black_alpha(140),
                })
                .show(ui, |ui| {
                    ui.set_width(width);
                    let (bar, _) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::hover());
                    ui.painter().rect_filled(
                        bar,
                        CornerRadius {
                            nw: 6,
                            ne: 6,
                            sw: 0,
                            se: 0,
                        },
                        t::DARK,
                    );
                    ui.painter().text(
                        bar.left_center() + Vec2::new(14.0, 0.0),
                        Align2::LEFT_CENTER,
                        title,
                        FontId::proportional(17.0),
                        t::LIGHT,
                    );
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            out = Some(add(ui));
                        });
                });
        });
    out
}

/// Blockbench `button` style (dark button, accent when confirm).
pub fn button(ui: &mut egui::Ui, label: &str, confirm: bool) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(15.5), t::TEXT);
    let size = Vec2::new((galley.size().x + 32.0).max(92.0), 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let (bg, fg) = match (confirm, resp.hovered()) {
        (true, false) => (t::ACCENT, t::ACCENT_TEXT),
        (true, true) => (t::ACCENT.gamma_multiply(1.15), t::ACCENT_TEXT),
        (false, false) => (t::BUTTON, t::TEXT),
        (false, true) => (t::SELECTED, t::LIGHT),
    };
    ui.painter().rect_filled(rect, 4.0, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(15.5),
        fg,
    );
    resp
}

pub fn dialogs(app: &mut BlockrustApp, ctx: &egui::Context) {
    if let Some(id) = app.shell.rename {
        if app.shell.rename_text.is_empty() {
            app.shell.rename_text = app.project.node_name(id).unwrap_or_default().to_owned();
        }
        let mut text = std::mem::take(&mut app.shell.rename_text);
        let result = dialog(ctx, "rename_dialog", "Renomear", 360.0, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(f32::INFINITY));
            r.request_focus();
            ui.add_space(10.0);
            let mut choice = None;
            ui.horizontal(|ui| {
                if button(ui, "Confirmar", true).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    choice = Some(true);
                }
                if button(ui, "Cancelar", false).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    choice = Some(false);
                }
            });
            choice
        })
        .flatten();
        match result {
            Some(true) => {
                app.rename_node(id, &text);
                app.shell.rename = None;
            }
            Some(false) => app.shell.rename = None,
            None => app.shell.rename_text = text,
        }
    }
    if app.ai.open {
        let mut open = true;
        let mut send = false;
        egui::Window::new("Assistente IA")
            .open(&mut open)
            .default_size([380.0, 460.0])
            .min_width(300.0)
            .resizable(true)
            .show(ctx, |ui| {
                let ai = &mut app.ai;
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("ai_model")
                        .selected_text(crate::ai_panel::MODELS[ai.model].1)
                        .show_ui(ui, |ui| {
                            for (i, (_, label)) in crate::ai_panel::MODELS.iter().enumerate() {
                                ui.selectable_value(&mut ai.model, i, *label);
                            }
                        });
                    if ui.small_button("Limpar").clicked() {
                        ai.clear();
                    }
                });
                if ai.key.trim().is_empty() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Chave da API da Anthropic (fica só na memória; ou defina ANTHROPIC_API_KEY):").small().color(t::SUBTLE));
                    ui.add(egui::TextEdit::singleline(&mut ai.key).password(true).hint_text("sk-ant-...").desired_width(f32::INFINITY));
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .min_scrolled_height(220.0)
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if ai.lines.is_empty() {
                            ui.label(egui::RichText::new("Peça mudanças no modelo aberto ou um modelo novo, por exemplo:\n• \"deixa o rabo maior e mais fofo\"\n• \"faz uma vaca de cogumelo andando\"\n• \"adiciona um chapéu de bruxa na cabeça\"").color(t::SUBTLE));
                        }
                        for line in &ai.lines {
                            let (who, color) = if line.user { ("Você", t::ACCENT) } else { ("IA", t::LIGHT) };
                            ui.label(egui::RichText::new(who).small().strong().color(color));
                            ui.label(egui::RichText::new(&line.text).color(t::TEXT));
                            ui.add_space(6.0);
                        }
                        if let Some(s) = &ai.status {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(egui::RichText::new(s).color(t::SUBTLE));
                            });
                        }
                    });
                ui.separator();
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut ai.input)
                        .hint_text("O que você quer mudar?")
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                let enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
                ui.horizontal(|ui| {
                    let ok = !ai.busy && !ai.input.trim().is_empty();
                    if ui.add_enabled(ok, egui::Button::new("Enviar")).clicked() || (enter && ok) {
                        send = true;
                    }
                    ui.label(egui::RichText::new("Enter envia, Shift+Enter quebra linha. Cada resposta vira um passo de desfazer.").small().color(t::SUBTLE));
                });
            });
        if send {
            let text = app.ai.input.trim_end_matches('\n').to_owned();
            app.ai.input = text;
            let project = app.project.clone();
            app.ai.send(&project);
        }
        if !open {
            app.ai.open = false;
        }
    }
    if app.plugins.open {
        let mut run: Option<(usize, String)> = None;
        let mut reload = false;
        let has_project = !app.project.elements.is_empty() || !app.project.groups.is_empty();
        let close = dialog(ctx, "plugins_dialog", "Extensões", 520.0, |ui| {
            ui.label("Plugins são scripts Rhai (.rhai) que mudam o modelo. Cada ação vira um passo de desfazer (Ctrl+Z).");
            ui.add_space(6.0);
            egui::ScrollArea::vertical()
                .max_height(380.0)
                .show(ui, |ui| {
                    for (i, p) in app.plugins.list.iter().enumerate() {
                        egui::Frame::new()
                            .fill(t::BACK)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(&p.name).strong().color(t::LIGHT));
                                    let origin = match &p.path {
                                        Some(path) => path.display().to_string(),
                                        None => "incluído".into(),
                                    };
                                    ui.label(egui::RichText::new(origin).small().color(t::SUBTLE));
                                });
                                if !p.description.is_empty() {
                                    ui.label(egui::RichText::new(&p.description).color(t::TEXT));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    for a in &p.actions {
                                        if ui
                                            .add_enabled(has_project, egui::Button::new(&a.name))
                                            .clicked()
                                        {
                                            run = Some((i, a.id.clone()));
                                        }
                                    }
                                });
                            });
                        ui.add_space(4.0);
                    }
                });
            if let Some(m) = &app.plugins.message {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(m).color(t::SUBTLE));
            }
            ui.add_space(6.0);
            let folders = crate::plugins::folders();
            ui.label(
                egui::RichText::new(format!(
                    "Para instalar, coloque arquivos .rhai em: {}",
                    folders
                        .iter()
                        .map(|f| f.display().to_string())
                        .collect::<Vec<_>>()
                        .join("  ou  ")
                ))
                .small()
                .color(t::SUBTLE),
            );
            let mut done = false;
            ui.horizontal(|ui| {
                if button(ui, "Recarregar", false).clicked() {
                    reload = true;
                }
                if button(ui, "Abrir pasta", false).clicked()
                    && let Some(dir) = folders.last()
                {
                    let _ = std::fs::create_dir_all(dir);
                    ui.ctx()
                        .open_url(egui::OpenUrl::new_tab(format!("file://{}", dir.display())));
                }
                if button(ui, "Fechar", true).clicked()
                    || ui.input(|i| i.key_pressed(egui::Key::Escape))
                {
                    done = true;
                }
            });
            done
        });
        if reload {
            app.plugins.reload();
        }
        if let Some((i, a)) = run {
            app.run_plugin(i, &a);
        }
        if close == Some(true) {
            app.plugins.open = false;
        }
    }
    if app.shell.about {
        let close = dialog(ctx, "about_dialog", "Sobre...", 420.0, |ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(388.0, 70.0), Sense::hover());
            t::paint_logo(ui.painter(), Pos2::new(r.left() + 32.0, r.center().y), 52.0);
            ui.painter().text(
                Pos2::new(r.left() + 70.0, r.center().y - 10.0),
                Align2::LEFT_CENTER,
                "Blockrust",
                FontId::new(30.0, t::headline_bold()),
                t::LIGHT,
            );
            ui.painter().text(
                Pos2::new(r.left() + 72.0, r.center().y + 18.0),
                Align2::LEFT_CENTER,
                format!("Versão {}", env!("CARGO_PKG_VERSION")),
                FontId::proportional(15.0),
                t::SUBTLE,
            );
            ui.label("Editor de modelos 3D em blocos escrito em Rust, baseado no Blockbench (GPL-3.0). Projeto independente, sem vínculo oficial com o Blockbench.");
            ui.add_space(6.0);
            ui.hyperlink_to(
                "Código-fonte do Blockrust",
                "https://github.com/ferronatin/Blockrust",
            );
            ui.hyperlink_to("Blockbench", "https://www.blockbench.net");
            ui.add_space(10.0);
            button(ui, "Fechar", true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
        });
        if close == Some(true) {
            app.shell.about = false;
        }
    }
}
