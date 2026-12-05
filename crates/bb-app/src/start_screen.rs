//! The start screen ("Nova aba"), laid out like Blockbench's
//! `js/interface/start_screen.ts`: splash art, quick setup, the "Novo" list
//! of formats by category, the format page and recent projects.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};

use crate::app::{BlockrustApp, PendingAction};
use crate::theme::{self as t, paint_icon};

pub struct StartState {
    pub selected_format: Option<&'static str>,
    pub list_view: bool,
    pub show_splash: bool,
    pub show_setup: bool,
    pub search: String,
    splash: Option<egui::TextureHandle>,
}

impl Default for StartState {
    fn default() -> Self {
        // Like Blockbench: the splash art appears after installing or updating,
        // the quick setup only on the very first launch.
        let welcomed = settings_file().and_then(|p| std::fs::read_to_string(p).ok());
        let first_run = welcomed.is_none();
        let new_version = welcomed.as_deref().map(str::trim) != Some(env!("CARGO_PKG_VERSION"));
        if new_version && let Some(f) = settings_file() {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(f, env!("CARGO_PKG_VERSION"));
        }
        StartState {
            selected_format: None,
            list_view: true,
            show_splash: new_version,
            show_setup: first_run,
            search: String::new(),
            splash: None,
        }
    }
}

fn settings_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from))
        .or_else(|| {
            std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
        })?;
    Some(base.join("Blockrust").join("welcomed"))
}

struct FormatEntry {
    id: &'static str,
    name: &'static str,
    icon: &'static str,
    description: &'static str,
    target: &'static [&'static str],
    notes: &'static [&'static str],
}

const GENERAL: &[FormatEntry] = &[
    FormatEntry {
        id: "free",
        name: "Modelo padrão",
        icon: "icon-format_free",
        description: "Modelo sem restrições. Para motores de jogos, renderização etc.",
        target: &[
            "Godot",
            "Unity",
            "Unreal Engine",
            "Sketchfab",
            "Blender",
            "Impressão 3D",
        ],
        notes: &[
            "Malhas, ossos e animações",
            "Cada textura pode ter seu próprio tamanho de UV",
            "Exporta OBJ, além do .bbmodel",
        ],
    },
    FormatEntry {
        id: "image",
        name: "Imagem",
        icon: "image",
        description: "Edita imagens no editor de imagem 2D",
        target: &[],
        notes: &[],
    },
];

const MINECRAFT: &[FormatEntry] = &[
    FormatEntry {
        id: "java_block",
        name: "Bloco/Item Java",
        icon: "icon-format_block",
        description: "Modelo de bloco ou item para a edição Java.",
        target: &["Minecraft: Java Edition"],
        notes: &[
            "Modelos não podem ser maiores que 3×3×3 blocos",
            "Rotações limitadas a 22,5° em um eixo por cubo",
            "Sem animações",
        ],
    },
    FormatEntry {
        id: "bedrock",
        name: "Modelo Bedrock",
        icon: "icon-format_bedrock",
        description: "Modelo para Minecraft: Bedrock Edition",
        target: &["Minecraft: Bedrock Edition"],
        notes: &["Cada modelo pode ter apenas uma textura"],
    },
    FormatEntry {
        id: "bedrock_block",
        name: "Bloco Bedrock",
        icon: "icon-format_bedrock_block",
        description: "Modelo de bloco para Minecraft: Bedrock Edition",
        target: &["Minecraft: Bedrock Edition"],
        notes: &["Blocos podem ter no máximo 30×30×30 pixels"],
    },
    FormatEntry {
        id: "modded_entity",
        name: "Entidade modificada",
        icon: "icon-format_java",
        description: "Modelos de entidade para mods. Pode ser exportado como arquivos .java class.",
        target: &["Minecraft: Java Edition"],
        notes: &["Cada modelo pode ter apenas uma textura"],
    },
    FormatEntry {
        id: "optifine_entity",
        name: "Entidade OptiFine",
        icon: "icon-format_optifine",
        description: "Modelo personalizado de entidade para OptiFine.",
        target: &["Minecraft: Java Edition com OptiFine"],
        notes: &[],
    },
    FormatEntry {
        id: "skin",
        name: "Skin do Minecraft",
        icon: "icon-player",
        description: "Edite skins de jogadores e entidades.",
        target: &["Minecraft: Java Edition", "Minecraft: Bedrock Edition"],
        notes: &[],
    },
];

fn find_format(id: &str) -> Option<&'static FormatEntry> {
    GENERAL.iter().chain(MINECRAFT).find(|f| f.id == id)
}

fn creatable(id: &str) -> bool {
    crate::actions::CREATABLE_FORMATS.contains(&id)
}

fn splash(app: &mut BlockrustApp, ctx: &egui::Context) -> egui::TextureHandle {
    if let Some(t) = &app.shell.start.splash {
        return t.clone();
    }
    let img = image::load_from_memory(include_bytes!("../assets/splash.png")).map(|i| i.to_rgba8());
    let color = match img {
        Ok(img) => egui::ColorImage::from_rgba_unmultiplied(
            [img.width() as usize, img.height() as usize],
            img.as_raw(),
        ),
        Err(_) => egui::ColorImage::new([4, 4], vec![t::DARK; 16]),
    };
    let handle = ctx.load_texture("splash", color, egui::TextureOptions::LINEAR);
    app.shell.start.splash = Some(handle.clone());
    handle
}

fn close_button(ui: &mut egui::Ui, rect: Rect, id: &str, color: Color32) -> bool {
    let r = Rect::from_center_size(rect.right_top() + Vec2::new(-20.0, 20.0), Vec2::splat(26.0));
    let resp = ui.interact(r, ui.scope_id().with(id), Sense::click());
    paint_icon(
        ui.painter(),
        r,
        "clear",
        22.0,
        if resp.hovered() { t::LIGHT } else { color },
    );
    resp.clicked()
}

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let full = ui.max_rect();
    // Background: linear-gradient(180deg, ui 5%, dark 60%).
    let mut mesh = egui::Mesh::default();
    let y5 = full.top() + full.height() * 0.05;
    let y60 = full.top() + full.height() * 0.6;
    for (y, c) in [
        (full.top(), t::UI),
        (y5, t::UI),
        (y60, t::DARK),
        (full.bottom(), t::DARK),
    ] {
        mesh.colored_vertex(Pos2::new(full.left(), y), c);
        mesh.colored_vertex(Pos2::new(full.right(), y), c);
    }
    for k in 0..3u32 {
        let i = k * 2;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    ui.painter().add(egui::Shape::mesh(mesh));

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = 1000.0f32.min(full.width() - 24.0);
            let left = full.center().x - width / 2.0;
            let mut y = full.top()
                + if app.shell.start.show_splash {
                    0.0
                } else {
                    36.0
                };
            ui.allocate_exact_size(Vec2::new(full.width(), 0.0), Sense::hover());

            if app.shell.start.show_splash {
                let tex = splash(app, ui.ctx());
                let h = width * tex.resolution()[1] as f32 / tex.resolution()[0] as f32;
                let r = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, h));
                ui.allocate_rect(
                    Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, h)),
                    Sense::hover(),
                );
                ui.painter().image(
                    tex.id(),
                    r,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
                let caption = "Modelos low-poly feitos com o servidor MCP do Blockrust";
                let at = r.right_bottom() + Vec2::new(-14.0, -18.0);
                for d in [
                    Vec2::new(1.0, 1.0),
                    Vec2::new(-1.0, 1.0),
                    Vec2::new(1.0, -1.0),
                    Vec2::new(0.0, 2.0),
                ] {
                    ui.painter().text(
                        at + d,
                        Align2::RIGHT_CENTER,
                        caption,
                        FontId::proportional(15.0),
                        Color32::from_black_alpha(200),
                    );
                }
                ui.painter().text(
                    at,
                    Align2::RIGHT_CENTER,
                    caption,
                    FontId::proportional(15.0),
                    Color32::WHITE,
                );
                if close_button(ui, r, "splash_close", Color32::WHITE) {
                    app.shell.start.show_splash = false;
                }
                y += h + 6.0;
            }

            if app.shell.start.show_setup {
                let h = 200.0;
                let r = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width, h));
                ui.allocate_rect(r, Sense::hover());
                ui.painter().rect_filled(r, 0.0, t::UI);
                ui.painter().text(
                    r.left_top() + Vec2::new(24.0, 42.0),
                    Align2::LEFT_CENTER,
                    "Configuração rápida",
                    FontId::new(32.0, t::headline()),
                    t::TEXT,
                );
                let row1 = r.top() + 96.0;
                ui.painter().text(
                    Pos2::new(r.left() + 24.0, row1),
                    Align2::LEFT_CENTER,
                    "Mapa de teclas:",
                    FontId::proportional(15.5),
                    t::TEXT,
                );
                dropdown_look(
                    ui,
                    Rect::from_min_size(
                        Pos2::new(r.left() + 144.0, row1 - 15.0),
                        Vec2::new(300.0, 30.0),
                    ),
                    "Padrão (Trackpad/Mouse)",
                );
                ui.painter().text(
                    Pos2::new(r.left() + 495.0, row1),
                    Align2::LEFT_CENTER,
                    "Idioma:",
                    FontId::proportional(15.5),
                    t::TEXT,
                );
                dropdown_look(
                    ui,
                    Rect::from_min_size(
                        Pos2::new(r.left() + 615.0, row1 - 15.0),
                        Vec2::new(300.0, 30.0),
                    ),
                    "Português (Brasil)",
                );
                let row2 = r.top() + 152.0;
                ui.painter().text(
                    Pos2::new(r.left() + 24.0, row2),
                    Align2::LEFT_CENTER,
                    "Tema:",
                    FontId::proportional(15.5),
                    t::TEXT,
                );
                let c = Pos2::new(r.left() + 162.0, row2);
                ui.painter().circle_filled(c, 17.0, t::DARK);
                ui.painter()
                    .circle_stroke(c, 17.0, Stroke::new(2.0, t::ACCENT));
                ui.painter().text(
                    c + Vec2::new(25.0, 0.0),
                    Align2::LEFT_CENTER,
                    "Escuro",
                    FontId::proportional(15.5),
                    t::TEXT,
                );
                if close_button(ui, r, "setup_close", t::TEXT) {
                    app.shell.start.show_setup = false;
                }
                y += h + 6.0;
            }

            // ---- "Novo" + format page / recent projects ----
            let top = y;
            let left_w = 300.0;
            let mut ly = top + 42.0;
            let lx = left + 25.0;
            let painter = ui.painter().clone();
            let mut section_bottom;
            // Background first (height known after layout: draw a big rect now, trim later).
            let bg_idx = painter.add(egui::Shape::Noop);
            painter.text(
                Pos2::new(lx, ly),
                Align2::LEFT_CENTER,
                "Novo",
                FontId::new(32.0, t::headline()),
                t::TEXT,
            );
            ly += 52.0;
            let mut clicked_format = None;
            let mut double_format = None;
            for (cat, list) in [("Geral", GENERAL), ("Minecraft", MINECRAFT)] {
                painter.text(
                    Pos2::new(lx + 4.0, ly),
                    Align2::LEFT_CENTER,
                    cat,
                    FontId::proportional(17.0),
                    t::SUBTLE,
                );
                ly += 31.0;
                for f in list {
                    let row = Rect::from_min_size(
                        Pos2::new(left + 6.0, ly - 17.0),
                        Vec2::new(left_w - 12.0, 34.0),
                    );
                    let resp =
                        ui.interact(row, ui.scope_id().with(("format", f.id)), Sense::click());
                    let selected = app.shell.start.selected_format == Some(f.id);
                    let fg = if selected {
                        painter.rect_filled(row, 4.0, t::ACCENT);
                        paint_icon(
                            &painter,
                            Rect::from_center_size(
                                Pos2::new(row.right() - 14.0, row.center().y),
                                Vec2::splat(18.0),
                            ),
                            "chevron_right",
                            22.0,
                            t::ACCENT_TEXT,
                        );
                        t::ACCENT_TEXT
                    } else if resp.hovered() {
                        t::LIGHT
                    } else {
                        t::TEXT
                    };
                    paint_icon(
                        &painter,
                        Rect::from_center_size(Pos2::new(lx + 11.0, ly), Vec2::splat(22.0)),
                        f.icon,
                        21.0,
                        fg,
                    );
                    painter.text(
                        Pos2::new(lx + 31.0, ly),
                        Align2::LEFT_CENTER,
                        f.name,
                        FontId::proportional(17.0),
                        fg,
                    );
                    if resp.clicked() {
                        clicked_format = Some(f.id);
                    }
                    if resp.double_clicked() {
                        double_format = Some(f.id);
                    }
                    ly += 35.0;
                }
                ly += 12.0;
            }
            painter.text(
                Pos2::new(lx + 4.0, ly),
                Align2::LEFT_CENTER,
                "Outros",
                FontId::proportional(17.0),
                t::SUBTLE,
            );
            ly += 31.0;
            for (icon, label, url) in [
                (
                    "help",
                    "Guia rápido para iniciantes",
                    "https://blockbench.net/quickstart",
                ),
                (
                    "menu_book",
                    "Blockbench Wiki",
                    "https://blockbench.net/wiki",
                ),
            ] {
                let row = Rect::from_min_size(
                    Pos2::new(left + 6.0, ly - 17.0),
                    Vec2::new(left_w - 12.0, 34.0),
                );
                let resp = ui.interact(row, ui.scope_id().with(("link", label)), Sense::click());
                let fg = if resp.hovered() { t::LIGHT } else { t::TEXT };
                paint_icon(
                    &painter,
                    Rect::from_center_size(Pos2::new(lx + 11.0, ly), Vec2::splat(22.0)),
                    icon,
                    21.0,
                    fg,
                );
                let g = painter.layout_no_wrap(label.into(), FontId::proportional(17.0), fg);
                let gw = g.size().x;
                painter.galley(Pos2::new(lx + 31.0, ly - g.size().y / 2.0), g, fg);
                paint_icon(
                    &painter,
                    Rect::from_center_size(
                        Pos2::new(lx + 31.0 + gw + 21.0, ly - 3.0),
                        Vec2::splat(18.0),
                    ),
                    "open_in_new",
                    17.0,
                    fg,
                );
                if resp.clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                ly += 35.0;
            }
            section_bottom = ly + 12.0;

            // Right side.
            let rx = left + 324.0;
            let rw = width - 324.0 - 38.0;
            if let Some(fid) = app.shell.start.selected_format
                && let Some(f) = find_format(fid)
            {
                let mut ry = top + 46.0;
                painter.text(
                    Pos2::new(rx, ry),
                    Align2::LEFT_CENTER,
                    f.name,
                    FontId::new(32.0, t::headline()),
                    t::TEXT,
                );
                let close = Rect::from_center_size(
                    Pos2::new(left + width - 34.0, top + 47.0),
                    Vec2::splat(28.0),
                );
                let cr = ui.interact(close, ui.scope_id().with("format_close"), Sense::click());
                paint_icon(
                    &painter,
                    close,
                    "clear",
                    22.0,
                    if cr.hovered() { t::LIGHT } else { t::TEXT },
                );
                if cr.clicked() {
                    app.shell.start.selected_format = None;
                }
                ry += 46.0;
                painter.text(
                    Pos2::new(rx, ry),
                    Align2::LEFT_CENTER,
                    f.description,
                    FontId::proportional(15.5),
                    t::TEXT,
                );
                ry += 36.0;
                if !f.target.is_empty() {
                    let g = painter.layout_no_wrap(
                        "Alvo".into(),
                        FontId::new(15.5, t::semibold()),
                        t::LIGHT,
                    );
                    let mut x = rx + g.size().x;
                    painter.galley(Pos2::new(rx, ry - g.size().y / 2.0), g, t::LIGHT);
                    painter.text(
                        Pos2::new(x + 4.0, ry),
                        Align2::LEFT_CENTER,
                        ":",
                        FontId::proportional(15.5),
                        t::TEXT,
                    );
                    x += 14.0;
                    for target in f.target {
                        let tg = painter.layout_no_wrap(
                            (*target).into(),
                            FontId::proportional(15.5),
                            t::ACCENT_TEXT,
                        );
                        let pill = Rect::from_min_size(
                            Pos2::new(x, ry - 14.0),
                            Vec2::new(tg.size().x + 20.0, 28.0),
                        );
                        if pill.right() > rx + rw {
                            break;
                        }
                        painter.rect_filled(pill, 14.0, t::ACCENT);
                        painter.galley(
                            Pos2::new(pill.left() + 10.0, ry - tg.size().y / 2.0),
                            tg,
                            t::ACCENT_TEXT,
                        );
                        x = pill.right() + 6.0;
                    }
                    ry += 60.0;
                }
                if !f.notes.is_empty() {
                    painter.text(
                        Pos2::new(rx, ry),
                        Align2::LEFT_CENTER,
                        "Saiba que:",
                        FontId::new(22.0, t::headline_regular()),
                        t::TEXT,
                    );
                    ry += 40.0;
                    for note in f.notes {
                        painter.circle_filled(Pos2::new(rx + 9.0, ry), 2.5, t::TEXT);
                        painter.text(
                            Pos2::new(rx + 24.0, ry),
                            Align2::LEFT_CENTER,
                            *note,
                            FontId::proportional(15.0),
                            t::TEXT,
                        );
                        ry += 32.0;
                    }
                }
                let ok = creatable(fid);
                if !ok {
                    ry += 8.0;
                    painter.text(
                        Pos2::new(rx, ry),
                        Align2::LEFT_CENTER,
                        "Este formato ainda não está disponível no Blockrust.",
                        FontId::proportional(15.0),
                        t::SUBTLE,
                    );
                }
                let button_y = (section_bottom - 64.0).max(ry + 40.0);
                let b = Rect::from_min_size(Pos2::new(rx, button_y), Vec2::new(rw, 40.0));
                let br = ui.interact(
                    b,
                    ui.scope_id().with("create_new"),
                    if ok { Sense::click() } else { Sense::hover() },
                );
                painter.rect_filled(
                    b,
                    4.0,
                    if br.hovered() && ok {
                        t::SELECTED
                    } else {
                        t::BUTTON
                    },
                );
                let fg = if ok { t::TEXT } else { t::SUBTLE };
                let g = painter.layout_no_wrap(
                    "Criar novo modelo".into(),
                    FontId::proportional(16.0),
                    fg,
                );
                let total = g.size().x + 26.0;
                let gx = b.center().x - total / 2.0;
                paint_icon(
                    &painter,
                    Rect::from_center_size(Pos2::new(gx + 8.0, b.center().y), Vec2::splat(20.0)),
                    "arrow_forward",
                    20.0,
                    fg,
                );
                painter.galley(Pos2::new(gx + 26.0, b.center().y - g.size().y / 2.0), g, fg);
                if br.clicked() && ok {
                    double_format = Some(fid);
                }
                section_bottom = section_bottom.max(button_y + 64.0);
            } else {
                // Recent projects.
                let mut ry = top + 46.0;
                painter.text(
                    Pos2::new(rx, ry),
                    Align2::LEFT_CENTER,
                    "Recente",
                    FontId::new(32.0, t::headline()),
                    t::TEXT,
                );
                // View buttons + search.
                let mut bx = left + width - 30.0;
                for (icon, list) in [("list", true), ("view_module", false)] {
                    let b = Rect::from_center_size(Pos2::new(bx - 18.0, ry), Vec2::new(36.0, 30.0));
                    let r = ui.interact(b, ui.scope_id().with(("view", icon)), Sense::click());
                    let sel = app.shell.start.list_view == list;
                    if sel {
                        painter.rect_filled(b, 4.0, t::ACCENT);
                    } else if r.hovered() {
                        painter.rect_filled(b, 4.0, t::SELECTED);
                    }
                    paint_icon(
                        &painter,
                        b,
                        icon,
                        22.0,
                        if sel { t::ACCENT_TEXT } else { t::TEXT },
                    );
                    if r.clicked() {
                        app.shell.start.list_view = list;
                    }
                    bx -= 38.0;
                }
                let sb = Rect::from_center_size(Pos2::new(bx - 18.0, ry), Vec2::new(36.0, 30.0));
                paint_icon(&painter, sb, "search", 22.0, t::TEXT);
                ry += 40.0;
                let search = app.shell.start.search.to_lowercase();
                let recent: Vec<_> = app
                    .shell
                    .recent
                    .iter()
                    .filter(|r| search.is_empty() || r.name.to_lowercase().contains(&search))
                    .cloned()
                    .collect();
                let mut open = None;
                if recent.is_empty() {
                    painter.text(
                        Pos2::new(rx, ry + 10.0),
                        Align2::LEFT_CENTER,
                        "Nenhum modelo recente",
                        FontId::proportional(15.5),
                        t::SUBTLE,
                    );
                    ry += 30.0;
                } else if app.shell.start.list_view {
                    for r in recent.iter().take(12) {
                        let row =
                            Rect::from_min_size(Pos2::new(rx - 4.0, ry), Vec2::new(rw + 8.0, 32.0));
                        let resp = ui.interact(
                            row,
                            ui.scope_id().with(("recent", r.path.display().to_string())),
                            Sense::click(),
                        );
                        let fg = if resp.hovered() { t::LIGHT } else { t::TEXT };
                        paint_icon(
                            &painter,
                            Rect::from_center_size(
                                Pos2::new(rx + 12.0, row.center().y),
                                Vec2::splat(22.0),
                            ),
                            crate::shell::format_icon(&r.format),
                            20.0,
                            fg,
                        );
                        painter.text(
                            Pos2::new(rx + 32.0, row.center().y),
                            Align2::LEFT_CENTER,
                            &r.name,
                            FontId::proportional(17.0),
                            fg,
                        );
                        let dir = r
                            .path
                            .parent()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        painter.text(
                            Pos2::new(rx + rw, row.center().y),
                            Align2::RIGHT_CENTER,
                            dir,
                            FontId::proportional(13.5),
                            t::SUBTLE,
                        );
                        if resp.on_hover_text(r.path.display().to_string()).clicked() {
                            open = Some(r.path.clone());
                        }
                        ry += 34.0;
                    }
                } else {
                    let tile = Vec2::new(180.0, 132.0);
                    let per_row = ((rw + 8.0) / (tile.x + 8.0)).floor().max(1.0) as usize;
                    for (i, r) in recent.iter().take(12).enumerate() {
                        let pos = Pos2::new(
                            rx + (i % per_row) as f32 * (tile.x + 8.0),
                            ry + (i / per_row) as f32 * (tile.y + 8.0),
                        );
                        let rect = Rect::from_min_size(pos, tile);
                        let resp = ui.interact(
                            rect,
                            ui.scope_id().with(("recent_tile", i)),
                            Sense::click(),
                        );
                        painter.rect_filled(
                            rect,
                            6.0,
                            if resp.hovered() { t::SELECTED } else { t::BACK },
                        );
                        paint_icon(
                            &painter,
                            Rect::from_center_size(
                                rect.center() - Vec2::new(0.0, 16.0),
                                Vec2::splat(56.0),
                            ),
                            crate::shell::format_icon(&r.format),
                            52.0,
                            t::SUBTLE,
                        );
                        painter.text(
                            Pos2::new(rect.left() + 10.0, rect.bottom() - 18.0),
                            Align2::LEFT_CENTER,
                            &r.name,
                            FontId::proportional(15.5),
                            t::TEXT,
                        );
                        if resp.on_hover_text(r.path.display().to_string()).clicked() {
                            open = Some(r.path.clone());
                        }
                    }
                    ry += (recent.len().min(12).div_ceil(per_row)) as f32 * (tile.y + 8.0);
                }
                ry += 14.0;
                let b = Rect::from_min_size(Pos2::new(rx, ry), Vec2::new(119.0, 32.0));
                let br = ui.interact(b, ui.scope_id().with("open_model"), Sense::click());
                painter.rect_filled(b, 4.0, if br.hovered() { t::SELECTED } else { t::BUTTON });
                painter.text(
                    b.center(),
                    Align2::CENTER_CENTER,
                    "Abrir modelo",
                    FontId::proportional(15.5),
                    if br.hovered() { t::LIGHT } else { t::TEXT },
                );
                if br.clicked() {
                    app.open_dialog();
                }
                section_bottom = section_bottom.max(ry + 60.0);
                if let Some(p) = open {
                    app.request(PendingAction::Open(p));
                }
            }

            let section = Rect::from_min_max(
                Pos2::new(left, top),
                Pos2::new(left + width, section_bottom),
            );
            painter.set(
                bg_idx,
                egui::Shape::Rect(
                    egui::epaint::RectShape::filled(section, CornerRadius::same(6), t::UI)
                        .with_blur_width(0.0),
                ),
            );
            ui.allocate_rect(
                Rect::from_min_size(
                    Pos2::new(left, top),
                    Vec2::new(width, section_bottom - top + 36.0),
                ),
                Sense::hover(),
            );

            if let Some(f) = clicked_format {
                app.shell.start.selected_format = Some(f);
            }
            if let Some(f) = double_format
                && creatable(f)
            {
                app.shell.start.selected_format = None;
                let format: &'static str = crate::actions::CREATABLE_FORMATS
                    .iter()
                    .find(|x| **x == f)
                    .copied()
                    .unwrap_or("free");
                app.request(PendingAction::New(format));
            }
        });
}

fn dropdown_look(ui: &egui::Ui, rect: Rect, text: &str) {
    ui.painter().rect_filled(rect, 3.0, t::BACK);
    ui.painter().text(
        rect.left_center() + Vec2::new(8.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(15.5),
        t::TEXT,
    );
    paint_icon(
        ui.painter(),
        Rect::from_center_size(
            Pos2::new(rect.right() - 14.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        "fa-caret-down",
        15.0,
        t::TEXT,
    );
}
