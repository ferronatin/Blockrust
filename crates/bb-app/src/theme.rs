//! Blockbench's default dark theme (`themes/dark.bbtheme`), fonts (Assistant,
//! Montserrat) and icon fonts (Material Icons, Font Awesome, Blockbench's
//! icomoon), with helpers to draw icons by their Blockbench names.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const UI: Color32 = rgb(0x1e2127);
pub const BACK: Color32 = rgb(0x181b1f);
pub const DARK: Color32 = rgb(0x101316);
pub const BORDER: Color32 = rgb(0x101316);
pub const SELECTED: Color32 = rgb(0x3b3e49);
pub const ELEVATED: Color32 = rgb(0x272a31);
pub const BUTTON: Color32 = rgb(0x33383f);
pub const BRIGHT_UI: Color32 = rgb(0xf4f3ff);
pub const ACCENT: Color32 = rgb(0x3e90ff);
pub const TEXT: Color32 = rgb(0xcacad4);
pub const LIGHT: Color32 = rgb(0xf4f3ff);
pub const ACCENT_TEXT: Color32 = rgb(0x000006);
pub const BRIGHT_UI_TEXT: Color32 = rgb(0x000006);
pub const SUBTLE: Color32 = rgb(0x848891);
pub const CHECKERBOARD: Color32 = rgb(0x14171b);
pub const AXIS_X: Color32 = rgb(0xfd3043);
pub const AXIS_Y: Color32 = rgb(0x26ec45);
pub const AXIS_Z: Color32 = rgb(0x2d5ee8);

pub const MENU_BAR_HEIGHT: f32 = 30.0;
pub const TAB_BAR_HEIGHT: f32 = 34.0;
pub const TOOLBAR_HEIGHT: f32 = 40.0;
pub const STATUS_BAR_HEIGHT: f32 = 26.0;
pub const PANEL_HEADER_HEIGHT: f32 = 40.0;
pub const LEFT_BAR_WIDTH: f32 = 366.0;
pub const RIGHT_BAR_WIDTH: f32 = 314.0;

/// Font families beyond egui's defaults.
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn headline() -> FontFamily {
    FontFamily::Name("headline".into())
}
pub fn headline_regular() -> FontFamily {
    FontFamily::Name("headline_regular".into())
}
pub fn headline_bold() -> FontFamily {
    FontFamily::Name("headline_bold".into())
}

struct Icons {
    map: HashMap<String, (FontFamily, char)>,
}

fn icons() -> &'static Icons {
    static ICONS: OnceLock<Icons> = OnceLock::new();
    ICONS.get_or_init(|| {
        let data = crate::ui_data::data();
        let mut map = HashMap::new();
        for (name, (font, cp)) in &data.icons {
            if let Some(c) = char::from_u32(*cp) {
                map.insert(name.clone(), (FontFamily::Name(font.as_str().into()), c));
            }
        }
        Icons { map }
    })
}

/// Glyph of a Blockbench icon name (`undo`, `fa-cube`, `fas.fa-lock`,
/// `icon-format_bedrock`...).
pub fn icon_glyph(name: &str) -> Option<(FontFamily, char)> {
    let icons = icons();
    if let Some(g) = icons.map.get(name) {
        return Some(g.clone());
    }
    // `fas.fa-x` and `fa-x` are the same glyph.
    if let Some(rest) = name.strip_prefix("fas.") {
        return icons.map.get(rest).cloned();
    }
    if name.starts_with("fa-") {
        return icons.map.get(&format!("fas.{name}")).cloned();
    }
    None
}

/// Draws an icon centered in `rect`. Falls back to a dot for unknown names.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, name: &str, size: f32, color: Color32) {
    match icon_glyph(name) {
        Some((family, c)) => {
            // Font Awesome glyphs are drawn a little smaller, like Blockbench.
            let size = match &family {
                FontFamily::Name(n) if n.starts_with("fa") => size * 0.82,
                _ => size,
            };
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                c.to_string(),
                FontId::new(size, family),
                color,
            );
        }
        None => {
            painter.circle_filled(rect.center(), size * 0.12, color);
        }
    }
}

/// The Blockrust mark: an isometric cube in the accent color.
pub fn paint_logo(painter: &egui::Painter, center: Pos2, size: f32) {
    let s = size / 2.0;
    let top = [
        center + Vec2::new(0.0, -s),
        center + Vec2::new(s * 0.9, -s * 0.5),
        center + Vec2::new(0.0, 0.0),
        center + Vec2::new(-s * 0.9, -s * 0.5),
    ];
    let left = [
        center + Vec2::new(-s * 0.9, -s * 0.5),
        center,
        center + Vec2::new(0.0, s),
        center + Vec2::new(-s * 0.9, s * 0.5),
    ];
    let right = [
        center,
        center + Vec2::new(s * 0.9, -s * 0.5),
        center + Vec2::new(s * 0.9, s * 0.5),
        center + Vec2::new(0.0, s),
    ];
    painter.add(egui::Shape::convex_polygon(
        top.to_vec(),
        rgb(0xff9a5c),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        left.to_vec(),
        rgb(0xe0632a),
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        right.to_vec(),
        rgb(0xb84a1c),
        Stroke::NONE,
    ));
}

fn font(bytes: &'static [u8]) -> Arc<egui::FontData> {
    Arc::new(egui::FontData::from_static(bytes))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_owned(), font(bytes));
    };
    add(
        &mut fonts,
        "assistant",
        include_bytes!("../assets/fonts/Assistant-Regular.ttf"),
    );
    add(
        &mut fonts,
        "assistant_semibold",
        include_bytes!("../assets/fonts/Assistant-SemiBold.ttf"),
    );
    add(
        &mut fonts,
        "montserrat",
        include_bytes!("../assets/fonts/Montserrat-ExtraLight.ttf"),
    );
    add(
        &mut fonts,
        "montserrat_regular",
        include_bytes!("../assets/fonts/Montserrat-Regular.ttf"),
    );
    add(
        &mut fonts,
        "montserrat_semibold",
        include_bytes!("../assets/fonts/Montserrat-SemiBold.ttf"),
    );
    add(
        &mut fonts,
        "material",
        include_bytes!("../assets/fonts/material-icons.ttf"),
    );
    add(
        &mut fonts,
        "fa",
        include_bytes!("../assets/fonts/fa-solid-900.ttf"),
    );
    add(
        &mut fonts,
        "fa_regular",
        include_bytes!("../assets/fonts/fa-regular-400.ttf"),
    );
    add(
        &mut fonts,
        "fa_brands",
        include_bytes!("../assets/fonts/fa-brands-400.ttf"),
    );
    add(
        &mut fonts,
        "icomoon",
        include_bytes!("../assets/fonts/icomoon.ttf"),
    );

    let prop = fonts.families.entry(FontFamily::Proportional).or_default();
    prop.insert(0, "assistant".into());
    for (family, first) in [
        ("semibold", "assistant_semibold"),
        ("headline", "montserrat"),
        ("headline_regular", "montserrat_regular"),
        ("headline_bold", "montserrat_semibold"),
    ] {
        let mut list = vec![first.to_owned(), "assistant".to_owned()];
        list.extend(
            fonts.families[&FontFamily::Proportional]
                .iter()
                .skip(1)
                .cloned(),
        );
        fonts.families.insert(FontFamily::Name(family.into()), list);
    }
    for name in ["material", "fa", "fa_regular", "fa_brands", "icomoon"] {
        fonts.families.insert(
            FontFamily::Name(name.into()),
            vec![name.to_owned(), "assistant".to_owned()],
        );
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        use egui::{FontId, TextStyle};
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(13.0)),
            (TextStyle::Body, FontId::proportional(15.0)),
            (TextStyle::Button, FontId::proportional(15.0)),
            (TextStyle::Heading, FontId::new(28.0, headline())),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.override_text_color = None;
        v.panel_fill = UI;
        v.window_fill = UI;
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.extreme_bg_color = BACK;
        v.faint_bg_color = ELEVATED;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, ACCENT_TEXT);
        v.window_corner_radius = egui::CornerRadius::same(4);
        v.menu_corner_radius = egui::CornerRadius::same(2);
        v.popup_shadow = egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        v.window_shadow = v.popup_shadow;
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
        let w = &mut v.widgets;
        let r = egui::CornerRadius::same(4);
        w.noninteractive.bg_fill = UI;
        w.noninteractive.weak_bg_fill = UI;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        w.inactive.bg_fill = BACK;
        w.inactive.weak_bg_fill = BUTTON;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.corner_radius = r;
        w.hovered.bg_fill = SELECTED;
        w.hovered.weak_bg_fill = SELECTED;
        w.hovered.bg_stroke = Stroke::NONE;
        w.hovered.fg_stroke = Stroke::new(1.0, LIGHT);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;
        w.active.bg_fill = ACCENT;
        w.active.weak_bg_fill = ACCENT;
        w.active.bg_stroke = Stroke::NONE;
        w.active.fg_stroke = Stroke::new(1.0, ACCENT_TEXT);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;
        w.open.bg_fill = SELECTED;
        w.open.weak_bg_fill = SELECTED;
        w.open.bg_stroke = Stroke::NONE;
        w.open.fg_stroke = Stroke::new(1.0, LIGHT);
        w.open.corner_radius = r;
        style.spacing.item_spacing = egui::vec2(4.0, 4.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.interact_size = egui::vec2(28.0, 28.0);
        style.spacing.menu_margin = egui::Margin::same(0);
        style.spacing.window_margin = egui::Margin::same(8);
        style.interaction.selectable_labels = false;
    });
}
