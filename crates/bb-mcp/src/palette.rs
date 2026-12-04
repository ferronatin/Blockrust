//! Palette textures for flat-shaded low-poly models.
//!
//! Every named color gets one row of four 4×4 px swatches: base, light
//! (lit/top faces), dark (shadowed/bottom faces) and accent (a warmer,
//! brighter variant for facets). Faces point their UVs into the middle of a
//! swatch, so a model is fully colored by one tiny texture, like most
//! hand-made low-poly assets.

use base64::Engine;

pub const SWATCH: u32 = 4;
pub const VARIANTS: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Base = 0,
    Light = 1,
    Dark = 2,
    Accent = 3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    /// Color names in the order they were first defined (rows of the texture).
    pub names: Vec<String>,
    pub colors: Vec<[u8; 3]>,
}

/// Parses `#rgb`, `#rrggbb`, `rgb(r,g,b)` or a few CSS color names.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().to_ascii_lowercase();
    if let Some(hex) = t.strip_prefix('#') {
        let n = |s: &str| u8::from_str_radix(s, 16).ok();
        return match hex.len() {
            3 => {
                let c: Vec<u8> = hex
                    .chars()
                    .filter_map(|c| u8::from_str_radix(&c.to_string(), 16).ok())
                    .collect();
                (c.len() == 3).then(|| [c[0] * 17, c[1] * 17, c[2] * 17])
            }
            6 | 8 => Some([n(&hex[0..2])?, n(&hex[2..4])?, n(&hex[4..6])?]),
            _ => None,
        };
    }
    if let Some(inner) = t.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let v: Vec<u8> = inner
            .split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .map(|f| f.clamp(0.0, 255.0) as u8)
            .collect();
        return (v.len() == 3).then(|| [v[0], v[1], v[2]]);
    }
    Some(match t.as_str() {
        "white" => [255, 255, 255],
        "black" => [20, 20, 24],
        "red" => [214, 64, 58],
        "orange" => [238, 136, 52],
        "yellow" => [246, 205, 70],
        "green" => [92, 168, 76],
        "blue" => [66, 120, 210],
        "purple" => [138, 92, 196],
        "pink" => [238, 140, 170],
        "brown" => [128, 84, 52],
        "gray" | "grey" => [128, 128, 132],
        _ => return None,
    })
}

fn to_hsl([r, g, b]: [u8; 3]) -> (f64, f64, f64) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if max == min {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let f = |mut t: f64| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round() as u8
    };
    [f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)]
}

/// Moves a hue towards `target` by up to `amount` degrees.
fn hue_towards(h: f64, target: f64, amount: f64) -> f64 {
    let diff = ((target - h + 540.0) % 360.0) - 180.0;
    h + diff.clamp(-amount, amount)
}

/// Hue-shifted shading: lights drift towards warm yellow, shadows towards
/// cool blue, like painted low-poly art (instead of plain black/white mixing).
pub fn variant(color: [u8; 3], v: Variant) -> [u8; 3] {
    let (h, s, l) = to_hsl(color);
    match v {
        Variant::Base => color,
        Variant::Light => from_hsl(hue_towards(h, 50.0, 8.0), s * 0.95, l + (1.0 - l) * 0.18),
        Variant::Dark => from_hsl(hue_towards(h, 230.0, 8.0), s * (0.95 - 0.25 * s), l * 0.8),
        Variant::Accent => from_hsl(
            hue_towards(h, 40.0, 14.0),
            (s * 1.1).min(1.0),
            l + (1.0 - l) * 0.08,
        ),
    }
}

impl Palette {
    pub fn index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n.eq_ignore_ascii_case(name))
    }

    /// Defines or redefines a color; new names are appended so existing
    /// swatch positions never move.
    pub fn set(&mut self, name: &str, color: [u8; 3]) -> usize {
        match self.index(name) {
            Some(i) => {
                self.colors[i] = color;
                i
            }
            None => {
                self.names.push(name.to_owned());
                self.colors.push(color);
                self.names.len() - 1
            }
        }
    }

    /// Resolves a color reference: a palette name, or a literal color
    /// (`#e07a3a`) which is added to the palette under its own text.
    pub fn resolve(&mut self, reference: &str) -> Result<usize, String> {
        if let Some(i) = self.index(reference) {
            return Ok(i);
        }
        match parse_color(reference) {
            Some(c) => Ok(self.set(reference, c)),
            None => Err(format!(
                "unknown color \"{reference}\": use a palette name ({}) or a hex color like #e07a3a",
                self.names.join(", ")
            )),
        }
    }

    pub fn width(&self) -> u32 {
        SWATCH * VARIANTS
    }

    /// Texture height: rows rounded up to a power of two (at least 16).
    pub fn height(&self) -> u32 {
        (self.names.len().max(1) as u32 * SWATCH)
            .next_power_of_two()
            .max(16)
    }

    /// UV rectangle `[u1, v1, u2, v2]` (in pixels) inside a swatch, inset so
    /// texture filtering never bleeds into neighbours.
    pub fn uv_rect(&self, index: usize, v: Variant) -> [f64; 4] {
        let x = (v as u32 * SWATCH) as f64;
        let y = (index as u32 * SWATCH) as f64;
        [
            x + 1.0,
            y + 1.0,
            x + SWATCH as f64 - 1.0,
            y + SWATCH as f64 - 1.0,
        ]
    }

    pub fn image(&self) -> image::RgbaImage {
        let mut img =
            image::RgbaImage::from_pixel(self.width(), self.height(), image::Rgba([0, 0, 0, 0]));
        for (row, color) in self.colors.iter().enumerate() {
            for v in [
                Variant::Base,
                Variant::Light,
                Variant::Dark,
                Variant::Accent,
            ] {
                let c = variant(*color, v);
                for dy in 0..SWATCH {
                    for dx in 0..SWATCH {
                        img.put_pixel(
                            v as u32 * SWATCH + dx,
                            row as u32 * SWATCH + dy,
                            image::Rgba([c[0], c[1], c[2], 255]),
                        );
                    }
                }
            }
        }
        img
    }

    pub fn data_url(&self) -> String {
        let mut png = Vec::new();
        self.image()
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encoding a PNG in memory cannot fail");
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        )
    }
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_parse_and_shade() {
        assert_eq!(parse_color("#fff"), Some([255, 255, 255]));
        assert_eq!(parse_color("#e07a3a"), Some([0xe0, 0x7a, 0x3a]));
        assert_eq!(parse_color("rgb(1, 2, 3)"), Some([1, 2, 3]));
        let base = [0xe0, 0x7a, 0x3a];
        let light = variant(base, Variant::Light);
        let dark = variant(base, Variant::Dark);
        let sum = |c: [u8; 3]| c.iter().map(|v| *v as u32).sum::<u32>();
        assert!(sum(light) > sum(base) && sum(dark) < sum(base));
    }

    #[test]
    fn palette_layout() {
        let mut p = Palette::default();
        p.set("fur", [200, 100, 50]);
        let i = p.resolve("#00ff00").unwrap();
        assert_eq!(i, 1);
        assert!(p.resolve("nope").is_err());
        assert_eq!((p.width(), p.height()), (16, 16));
        let img = p.image();
        assert_eq!(img.get_pixel(1, 1).0, [200, 100, 50, 255]);
        assert_eq!(p.uv_rect(1, Variant::Dark), [9.0, 5.0, 11.0, 7.0]);
    }
}
