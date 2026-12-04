//! Texture painting, ported in spirit from Blockbench's `js/texturing/painter.js`
//! and `layers.ts`.
//!
//! A [`Canvas`] holds a texture as a stack of layers (bottom first, as in
//! Blockbench). Tools work in texture pixels on one layer; [`Canvas::composite`]
//! flattens the stack for display and saving. [`Canvas::write_to`] stores the
//! result back into a [`bb_core::Texture`] in the `.bbmodel` layout: the
//! flattened PNG in `source` and, when there is more than one layer, each layer
//! as a `data_url`.

use base64::Engine;
use bb_core::Texture;
use image::{Rgba, RgbaImage};
use serde_json::{Map, Value, json};

/// Layer blend modes Blockrust composites. Blockbench has more; unknown modes
/// are kept in the file and drawn as `Default`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    Default,
    Multiply,
    Add,
    Screen,
    Darken,
    Lighten,
    Difference,
}

impl BlendMode {
    pub fn from_name(name: &str) -> BlendMode {
        match name {
            "multiply" => BlendMode::Multiply,
            "add" => BlendMode::Add,
            "screen" => BlendMode::Screen,
            "darken" => BlendMode::Darken,
            "lighten" => BlendMode::Lighten,
            "difference" => BlendMode::Difference,
            _ => BlendMode::Default,
        }
    }

    fn mix(self, dst: f32, src: f32) -> f32 {
        match self {
            BlendMode::Default => src,
            BlendMode::Multiply => dst * src,
            BlendMode::Add => (dst + src).min(1.0),
            BlendMode::Screen => 1.0 - (1.0 - dst) * (1.0 - src),
            BlendMode::Darken => dst.min(src),
            BlendMode::Lighten => dst.max(src),
            BlendMode::Difference => (dst - src).abs(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub image: RgbaImage,
    pub offset: [i32; 2],
    /// 0..=100 like Blockbench.
    pub opacity: f32,
    pub visible: bool,
    /// Blockbench blend mode name (`default`, `multiply`, ...).
    pub blend_mode: String,
    /// Other saved properties (scale, uuid, ...), written back unchanged.
    pub extra: Map<String, Value>,
}

impl Layer {
    pub fn new(name: &str, width: u32, height: u32) -> Layer {
        Layer {
            name: name.into(),
            image: RgbaImage::new(width, height),
            offset: [0, 0],
            opacity: 100.0,
            visible: true,
            blend_mode: "default".into(),
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    /// Bottom layer first.
    pub layers: Vec<Layer>,
    /// `true` when the texture uses Blockbench's layer system.
    pub layers_enabled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushShape {
    /// Blockbench's default for pixel art.
    #[default]
    Square,
    Round,
}

/// Pixel rectangle `[x0, y0, x1, y1)` that limits painting (a selection).
pub type ClipRect = [i64; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushSettings {
    pub color: [u8; 4],
    /// Brush width in pixels.
    pub size: u32,
    /// 0..=1
    pub opacity: f32,
    pub eraser: bool,
    pub shape: BrushShape,
    /// 0 = hard edge, 1 = fades from the centre (round brushes only).
    pub softness: f32,
    /// Only pixels inside this rectangle are painted.
    pub clip: Option<ClipRect>,
}

impl Default for BrushSettings {
    fn default() -> Self {
        BrushSettings {
            color: [0, 0, 0, 255],
            size: 1,
            opacity: 1.0,
            eraser: false,
            shape: BrushShape::Square,
            softness: 0.0,
            clip: None,
        }
    }
}

fn inside(clip: Option<ClipRect>, x: i64, y: i64) -> bool {
    clip.is_none_or(|[x0, y0, x1, y1]| x >= x0 && y >= y0 && x < x1 && y < y1)
}

/// Brush strength at an offset from the brush centre (0..=1).
fn brush_strength(brush: &BrushSettings, dx: i64, dy: i64) -> f32 {
    let size = brush.size.max(1) as f32;
    match brush.shape {
        BrushShape::Square => 1.0,
        BrushShape::Round => {
            // Pixel centres; even sizes are centred between pixels.
            let off = if brush.size.is_multiple_of(2) {
                0.5
            } else {
                0.0
            };
            let (fx, fy) = (dx as f32 + off, dy as f32 + off);
            let dist = (fx * fx + fy * fy).sqrt();
            let r = size / 2.0;
            if dist > r {
                return 0.0;
            }
            let soft = brush.softness.clamp(0.0, 1.0);
            if soft <= 0.0 {
                return 1.0;
            }
            let inner = r * (1.0 - soft);
            if dist <= inner {
                1.0
            } else {
                let t = ((dist - inner) / (r - inner).max(1e-6)).clamp(0.0, 1.0);
                1.0 - t * t * (3.0 - 2.0 * t)
            }
        }
    }
}

pub fn decode_data_url(url: &str) -> Option<RgbaImage> {
    let (_, data) = url.split_once(";base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8())
}

pub fn encode_data_url(img: &RgbaImage) -> String {
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding a PNG into memory cannot fail");
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

fn get_f32(m: &Map<String, Value>, key: &str, default: f32) -> f32 {
    m.get(key)
        .and_then(Value::as_f64)
        .map_or(default, |v| v as f32)
}

impl Canvas {
    /// A single transparent layer.
    pub fn blank(width: u32, height: u32) -> Canvas {
        Canvas {
            width,
            height,
            layers: vec![Layer::new("layer", width, height)],
            layers_enabled: false,
        }
    }

    /// Builds a canvas from a texture. `flat` is the texture's decoded image
    /// (from its file or `source`), used when it has no layers.
    pub fn from_texture(texture: &Texture, flat: Option<RgbaImage>) -> Canvas {
        let layers_enabled = texture
            .extra
            .get("layers_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let saved_layers = texture.extra.get("layers").and_then(Value::as_array);
        if layers_enabled && let Some(list) = saved_layers {
            let mut layers = Vec::new();
            for entry in list {
                let Some(obj) = entry.as_object() else {
                    continue;
                };
                let Some(image) = obj
                    .get("data_url")
                    .and_then(Value::as_str)
                    .and_then(decode_data_url)
                else {
                    continue;
                };
                let offset = obj
                    .get("offset")
                    .and_then(Value::as_array)
                    .map_or([0, 0], |a| {
                        [0, 1].map(|i| a.get(i).and_then(Value::as_f64).unwrap_or(0.0) as i32)
                    });
                let mut extra = obj.clone();
                for k in [
                    "name",
                    "offset",
                    "opacity",
                    "visible",
                    "blend_mode",
                    "width",
                    "height",
                    "data_url",
                ] {
                    extra.remove(k);
                }
                layers.push(Layer {
                    name: obj
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("layer")
                        .to_owned(),
                    image,
                    offset,
                    opacity: get_f32(obj, "opacity", 100.0),
                    visible: obj.get("visible").and_then(Value::as_bool).unwrap_or(true),
                    blend_mode: obj
                        .get("blend_mode")
                        .and_then(Value::as_str)
                        .unwrap_or("default")
                        .to_owned(),
                    extra,
                });
            }
            if !layers.is_empty() {
                let width = texture.width.unwrap_or(layers[0].image.width());
                let height = texture.height.unwrap_or(layers[0].image.height());
                return Canvas {
                    width,
                    height,
                    layers,
                    layers_enabled: true,
                };
            }
        }
        match flat {
            Some(img) => Canvas {
                width: img.width(),
                height: img.height(),
                layers: vec![Layer {
                    image: img,
                    ..Layer::new("layer", 0, 0)
                }],
                layers_enabled: false,
            },
            None => {
                let w = texture.width.unwrap_or(16).max(1);
                let h = texture.height.unwrap_or(16).max(1);
                Canvas::blank(w, h)
            }
        }
    }

    /// Flattens the visible layers.
    pub fn composite(&self) -> RgbaImage {
        let mut out = RgbaImage::new(self.width, self.height);
        for layer in self.layers.iter().filter(|l| l.visible) {
            let mode = BlendMode::from_name(&layer.blend_mode);
            let opacity = (layer.opacity / 100.0).clamp(0.0, 1.0);
            for (lx, ly, px) in layer.image.enumerate_pixels() {
                let x = lx as i64 + layer.offset[0] as i64;
                let y = ly as i64 + layer.offset[1] as i64;
                if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
                    continue;
                }
                let sa = px[3] as f32 / 255.0 * opacity;
                if sa <= 0.0 {
                    continue;
                }
                let dst = out.get_pixel_mut(x as u32, y as u32);
                let da = dst[3] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                for c in 0..3 {
                    let s = px[c] as f32 / 255.0;
                    let d = dst[c] as f32 / 255.0;
                    // Blend against what is below where there is something below.
                    let blended = mode.mix(d, s) * da + s * (1.0 - da);
                    let v = (blended * sa + d * da * (1.0 - sa)) / out_a.max(1e-6);
                    dst[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
                dst[3] = (out_a * 255.0).round() as u8;
            }
        }
        out
    }

    /// Writes the canvas into the texture: flattened PNG as `source`, and the
    /// layers in Blockbench's format when layers are enabled.
    pub fn write_to(&self, texture: &mut Texture) {
        texture.source = Some(encode_data_url(&self.composite()));
        texture.width = Some(self.width);
        texture.height = Some(self.height);
        texture.internal = true;
        texture.saved = false;
        texture
            .extra
            .insert("layers_enabled".into(), json!(self.layers_enabled));
        if self.layers_enabled {
            let layers: Vec<Value> = self
                .layers
                .iter()
                .map(|l| {
                    let mut o = Map::new();
                    o.insert("type".into(), json!("layer"));
                    o.insert("name".into(), json!(l.name));
                    o.insert("offset".into(), json!(l.offset));
                    o.insert("opacity".into(), json!(l.opacity));
                    o.insert("visible".into(), json!(l.visible));
                    o.insert("blend_mode".into(), json!(l.blend_mode));
                    for (k, v) in &l.extra {
                        o.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                    o.insert("width".into(), json!(l.image.width()));
                    o.insert("height".into(), json!(l.image.height()));
                    o.insert("data_url".into(), json!(encode_data_url(&l.image)));
                    Value::Object(o)
                })
                .collect();
            texture.extra.insert("layers".into(), Value::Array(layers));
        } else {
            texture.extra.remove("layers");
        }
    }

    /// Turns on layers (the current image becomes the first layer).
    pub fn enable_layers(&mut self) {
        self.layers_enabled = true;
    }

    pub fn add_layer(&mut self, above: usize) -> usize {
        self.layers_enabled = true;
        let n = self.layers.len() + 1;
        let at = (above + 1).min(self.layers.len());
        self.layers.insert(
            at,
            Layer::new(&format!("layer {n}"), self.width, self.height),
        );
        at
    }

    /// Converts a layer-local pixel from canvas coordinates.
    fn to_layer(&self, layer: usize, x: i64, y: i64) -> Option<(u32, u32)> {
        let l = self.layers.get(layer)?;
        let lx = x - l.offset[0] as i64;
        let ly = y - l.offset[1] as i64;
        (lx >= 0 && ly >= 0 && lx < l.image.width() as i64 && ly < l.image.height() as i64)
            .then_some((lx as u32, ly as u32))
    }

    fn stamp(&mut self, layer: usize, cx: i64, cy: i64, brush: &BrushSettings) {
        let size = brush.size.max(1) as i64;
        // Brush centred on the pixel, like Blockbench's editSquare/editCircle.
        let start = -(size - 1) / 2;
        for dy in start..start + size {
            for dx in start..start + size {
                if !inside(brush.clip, cx + dx, cy + dy) {
                    continue;
                }
                let strength = brush_strength(brush, dx, dy);
                if strength <= 0.0 {
                    continue;
                }
                let Some((lx, ly)) = self.to_layer(layer, cx + dx, cy + dy) else {
                    continue;
                };
                let opacity = brush.opacity.clamp(0.0, 1.0) * strength;
                let px = self.layers[layer].image.get_pixel_mut(lx, ly);
                if brush.eraser {
                    let a = px[3] as f32 * (1.0 - opacity);
                    px[3] = a.round() as u8;
                } else {
                    *px = blend_over(*px, brush.color, opacity);
                }
            }
        }
    }

    /// Makes the pixels of a layer inside `rect` transparent (delete selection).
    pub fn clear_rect(&mut self, layer: usize, rect: ClipRect) {
        let [x0, y0, x1, y1] = rect;
        for y in y0..y1 {
            for x in x0..x1 {
                if let Some((lx, ly)) = self.to_layer(layer, x, y) {
                    self.layers[layer]
                        .image
                        .put_pixel(lx, ly, Rgba([0, 0, 0, 0]));
                }
            }
        }
    }

    /// Paints a straight line of brush stamps from `from` to `to` (pixel
    /// coordinates, inclusive), skipping `from` when `skip_start` is set so
    /// connected segments do not paint the joint twice.
    pub fn stroke(
        &mut self,
        layer: usize,
        from: (i64, i64),
        to: (i64, i64),
        brush: &BrushSettings,
        skip_start: bool,
    ) {
        let (mut x0, mut y0) = from;
        let (x1, y1) = to;
        let dx = (x1 - x0).abs();
        let dy = -(y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut first = true;
        loop {
            if !(first && skip_start) {
                self.stamp(layer, x0, y0, brush);
            }
            first = false;
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    /// Flood fill on a layer: replaces the contiguous area of the clicked
    /// color (within `tolerance`, 0..=255 per channel). Returns the number of
    /// pixels changed.
    pub fn fill(&mut self, layer: usize, x: i64, y: i64, color: [u8; 4], tolerance: u8) -> usize {
        self.fill_clipped(layer, x, y, color, tolerance, None)
    }

    /// Flood fill limited to a selection rectangle.
    pub fn fill_clipped(
        &mut self,
        layer: usize,
        x: i64,
        y: i64,
        color: [u8; 4],
        tolerance: u8,
        clip: Option<ClipRect>,
    ) -> usize {
        if !inside(clip, x, y) {
            return 0;
        }
        let offset = self.layers.get(layer).map_or([0, 0], |l| l.offset);
        let Some((lx, ly)) = self.to_layer(layer, x, y) else {
            return 0;
        };
        let img = &mut self.layers[layer].image;
        let target = *img.get_pixel(lx, ly);
        let replacement = Rgba(color);
        if target == replacement {
            return 0;
        }
        let close = |p: &Rgba<u8>| {
            (0..4).all(|i| (p[i] as i16 - target[i] as i16).unsigned_abs() <= tolerance as u16)
        };
        let (w, h) = img.dimensions();
        let mut seen = vec![false; (w * h) as usize];
        let mut stack = vec![(lx, ly)];
        let mut changed = 0;
        while let Some((px, py)) = stack.pop() {
            let idx = (py * w + px) as usize;
            if seen[idx]
                || !close(img.get_pixel(px, py))
                || !inside(
                    clip,
                    px as i64 + offset[0] as i64,
                    py as i64 + offset[1] as i64,
                )
            {
                continue;
            }
            seen[idx] = true;
            img.put_pixel(px, py, replacement);
            changed += 1;
            if px > 0 {
                stack.push((px - 1, py));
            }
            if px + 1 < w {
                stack.push((px + 1, py));
            }
            if py > 0 {
                stack.push((px, py - 1));
            }
            if py + 1 < h {
                stack.push((px, py + 1));
            }
        }
        changed
    }

    /// Color of the flattened image at a pixel.
    pub fn pick(&self, x: i64, y: i64) -> Option<[u8; 4]> {
        if x < 0 || y < 0 || x >= self.width as i64 || y >= self.height as i64 {
            return None;
        }
        Some(self.composite().get_pixel(x as u32, y as u32).0)
    }
}

/// Source-over blend of `color` at `opacity` onto `dst`.
pub fn blend_over(dst: Rgba<u8>, color: [u8; 4], opacity: f32) -> Rgba<u8> {
    let sa = color[3] as f32 / 255.0 * opacity.clamp(0.0, 1.0);
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return Rgba([0, 0, 0, 0]);
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let v = (color[c] as f32 * sa + dst[c] as f32 * da * (1.0 - sa)) / out_a;
        out[c] = v.round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (out_a * 255.0).round() as u8;
    Rgba(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];

    fn brush(color: [u8; 4], size: u32) -> BrushSettings {
        BrushSettings {
            color,
            size,
            ..Default::default()
        }
    }

    #[test]
    fn line_and_square_brush() {
        let mut c = Canvas::blank(16, 16);
        c.stroke(0, (0, 0), (5, 0), &brush(RED, 1), false);
        let img = c.composite();
        for x in 0..=5 {
            assert_eq!(img.get_pixel(x, 0).0, RED);
        }
        assert_eq!(img.get_pixel(6, 0).0, [0, 0, 0, 0]);

        let mut c = Canvas::blank(16, 16);
        c.stroke(0, (8, 8), (8, 8), &brush(BLUE, 3), false);
        let img = c.composite();
        let painted = img.pixels().filter(|p| p.0 == BLUE).count();
        assert_eq!(painted, 9);
    }

    #[test]
    fn eraser_and_opacity() {
        let mut c = Canvas::blank(4, 4);
        c.stroke(0, (1, 1), (1, 1), &brush(RED, 1), false);
        let half = BrushSettings {
            opacity: 0.5,
            eraser: true,
            ..brush(RED, 1)
        };
        c.stroke(0, (1, 1), (1, 1), &half, false);
        let a = c.layers[0].image.get_pixel(1, 1)[3];
        assert!((127..=128).contains(&a), "{a}");
    }

    #[test]
    fn fill_stays_inside_border() {
        let mut c = Canvas::blank(8, 8);
        // A closed red square outline from (1,1) to (6,6).
        let b = brush(RED, 1);
        c.stroke(0, (1, 1), (6, 1), &b, false);
        c.stroke(0, (6, 1), (6, 6), &b, false);
        c.stroke(0, (6, 6), (1, 6), &b, false);
        c.stroke(0, (1, 6), (1, 1), &b, false);
        let changed = c.fill(0, 3, 3, BLUE, 0);
        assert_eq!(changed, 16); // 4x4 interior
        assert_eq!(c.pick(0, 0), Some([0, 0, 0, 0]));
        assert_eq!(c.pick(3, 3), Some(BLUE));
    }

    #[test]
    fn layers_composite_and_roundtrip() {
        let mut c = Canvas::blank(2, 1);
        c.stroke(0, (0, 0), (1, 0), &brush(RED, 1), false);
        let top = c.add_layer(0);
        c.stroke(top, (1, 0), (1, 0), &brush(BLUE, 1), false);
        c.layers[top].opacity = 50.0;
        let img = c.composite();
        assert_eq!(img.get_pixel(0, 0).0, RED);
        let mixed = img.get_pixel(1, 0).0;
        assert!(mixed[0] > 100 && mixed[2] > 100, "{mixed:?}");

        let mut t = Texture::default();
        c.write_to(&mut t);
        assert_eq!(t.extra["layers"].as_array().unwrap().len(), 2);
        let back = Canvas::from_texture(&t, None);
        assert_eq!(back.layers.len(), 2);
        assert_eq!(back.layers[1].opacity, 50.0);
        assert_eq!(back.composite(), img);
        // The flattened image is what other programs see.
        assert_eq!(decode_data_url(t.source.as_deref().unwrap()).unwrap(), img);
    }

    #[test]
    fn round_and_soft_brushes() {
        let mut c = Canvas::blank(16, 16);
        let round = BrushSettings {
            shape: BrushShape::Round,
            ..brush(RED, 5)
        };
        c.stroke(0, (8, 8), (8, 8), &round, false);
        let img = c.composite();
        // Corners of the 5x5 box stay empty, the centre and edges are painted.
        assert_eq!(img.get_pixel(6, 6).0[3], 0);
        assert_eq!(img.get_pixel(8, 8).0, RED);
        assert_eq!(img.get_pixel(8, 6).0, RED);

        let mut c = Canvas::blank(16, 16);
        let soft = BrushSettings {
            shape: BrushShape::Round,
            softness: 1.0,
            ..brush(RED, 9)
        };
        c.stroke(0, (8, 8), (8, 8), &soft, false);
        let img = c.composite();
        let centre = img.get_pixel(8, 8).0[3];
        let edge = img.get_pixel(11, 8).0[3];
        assert_eq!(centre, 255);
        assert!(edge > 0 && edge < centre, "soft edge fades: {edge}");
    }

    #[test]
    fn selection_clips_tools() {
        let mut c = Canvas::blank(8, 8);
        let clip = Some([2, 2, 4, 4]);
        c.stroke(
            0,
            (0, 3),
            (7, 3),
            &BrushSettings {
                clip,
                ..brush(RED, 1)
            },
            false,
        );
        let painted = c.composite().pixels().filter(|p| p.0 == RED).count();
        assert_eq!(painted, 2);
        let filled = c.fill_clipped(0, 2, 2, BLUE, 0, clip);
        assert_eq!(filled, 2, "only the empty pixels inside the selection");
        c.clear_rect(0, [2, 2, 4, 4]);
        assert!(c.composite().pixels().all(|p| p.0[3] == 0));
    }

    #[test]
    fn multiply_blend() {
        let mut c = Canvas::blank(1, 1);
        c.stroke(0, (0, 0), (0, 0), &brush([200, 100, 50, 255], 1), false);
        let top = c.add_layer(0);
        c.stroke(top, (0, 0), (0, 0), &brush([128, 128, 128, 255], 1), false);
        c.layers[top].blend_mode = "multiply".into();
        let p = c.composite().get_pixel(0, 0).0;
        assert_eq!(p, [100, 50, 25, 255]);
    }
}
