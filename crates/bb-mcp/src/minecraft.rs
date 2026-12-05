//! Minecraft-style models: blocks, items and entities made of boxes with
//! pixel-art textures at the game's texel density (1 texel per unit, 16 per
//! block), Minecraft UV layouts (box UV for entities, per-face UV for
//! blocks and items), sprite items extruded like `item/generated`, display
//! presets and animation presets.

use std::collections::HashMap;

use bb_core::{Cube, Element, FaceDirection, FaceTexture, Group, Project, Texture};
use serde_json::{Map, Value, json};

use crate::palette::{Palette, parse_color};
use crate::pixel::{
    Atlas, Facing, Img, Material, Rgba, draw_art, mob_shading, pack, paint_belly, paint_markings,
    shade,
};
use crate::spec::{Stats, build_animation, expand_parts, num, opt_num, req3, vec3};

type Res<T> = Result<T, String>;
/// ASCII art rows, their colours and the top-left offset on the face.
type Art = (Vec<String>, HashMap<char, Rgba>, (i64, i64));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Block,
    Item,
    Entity,
}

/// Vanilla display transforms (`block/block.json`, `item/generated.json`,
/// `item/handheld.json`).
pub fn display_preset(name: &str) -> Option<Value> {
    Some(match name {
        "block" => json!({
            "gui": {"rotation": [30, 225, 0], "translation": [0, 0, 0], "scale": [0.625, 0.625, 0.625]},
            "ground": {"rotation": [0, 0, 0], "translation": [0, 3, 0], "scale": [0.25, 0.25, 0.25]},
            "fixed": {"rotation": [0, 0, 0], "translation": [0, 0, 0], "scale": [0.5, 0.5, 0.5]},
            "thirdperson_righthand": {"rotation": [75, 45, 0], "translation": [0, 2.5, 0], "scale": [0.375, 0.375, 0.375]},
            "thirdperson_lefthand": {"rotation": [75, 45, 0], "translation": [0, 2.5, 0], "scale": [0.375, 0.375, 0.375]},
            "firstperson_righthand": {"rotation": [0, 45, 0], "translation": [0, 0, 0], "scale": [0.4, 0.4, 0.4]},
            "firstperson_lefthand": {"rotation": [0, 225, 0], "translation": [0, 0, 0], "scale": [0.4, 0.4, 0.4]},
            "head": {"rotation": [0, 0, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]}
        }),
        "item" | "generated" => json!({
            "ground": {"rotation": [0, 0, 0], "translation": [0, 2, 0], "scale": [0.5, 0.5, 0.5]},
            "head": {"rotation": [0, 180, 0], "translation": [0, 13, 7], "scale": [1, 1, 1]},
            "thirdperson_righthand": {"rotation": [0, 0, 0], "translation": [0, 3, 1], "scale": [0.55, 0.55, 0.55]},
            "thirdperson_lefthand": {"rotation": [0, 0, 0], "translation": [0, 3, 1], "scale": [0.55, 0.55, 0.55]},
            "firstperson_righthand": {"rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": [0.68, 0.68, 0.68]},
            "firstperson_lefthand": {"rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": [0.68, 0.68, 0.68]},
            "fixed": {"rotation": [0, 180, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]},
            "gui": {"rotation": [0, 0, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]}
        }),
        "handheld" => json!({
            "ground": {"rotation": [0, 0, 0], "translation": [0, 2, 0], "scale": [0.5, 0.5, 0.5]},
            "head": {"rotation": [0, 180, 0], "translation": [0, 13, 7], "scale": [1, 1, 1]},
            "thirdperson_righthand": {"rotation": [0, -90, 55], "translation": [0, 4, 0.5], "scale": [0.85, 0.85, 0.85]},
            "thirdperson_lefthand": {"rotation": [0, 90, -55], "translation": [0, 4, 0.5], "scale": [0.85, 0.85, 0.85]},
            "firstperson_righthand": {"rotation": [0, -90, 25], "translation": [1.13, 3.2, 1.13], "scale": [0.68, 0.68, 0.68]},
            "firstperson_lefthand": {"rotation": [0, 90, -25], "translation": [1.13, 3.2, 1.13], "scale": [0.68, 0.68, 0.68]},
            "fixed": {"rotation": [0, 180, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]},
            "gui": {"rotation": [0, 0, 0], "translation": [0, 0, 0], "scale": [1, 1, 1]}
        }),
        _ => return None,
    })
}

/// Colour references: palette names or literal colours.
struct Colors<'a> {
    palette: &'a mut Palette,
}

impl Colors<'_> {
    fn rgb(&mut self, r: &str, at: &str) -> Res<[u8; 3]> {
        let i = self.palette.resolve(r).map_err(|e| format!("{at}: {e}"))?;
        Ok(self.palette.colors[i])
    }

    fn rgba(&mut self, r: &str, at: &str) -> Res<Rgba> {
        if r.eq_ignore_ascii_case("transparent") || r.eq_ignore_ascii_case("clear") {
            return Ok([0, 0, 0, 0]);
        }
        // `name-1`, `name+2`: a shade of a palette colour.
        if let Some((name, k)) = r.rsplit_once(['+', '-'])
            && let Ok(v) = k.parse::<f32>()
            && self.palette.index(name).is_some()
        {
            let sign = if r[name.len()..].starts_with('-') {
                -1.0
            } else {
                1.0
            };
            let c = self.rgb(name, at)?;
            return Ok(shade(c, sign * v));
        }
        let c = self.rgb(r, at)?;
        Ok([c[0], c[1], c[2], 255])
    }

    fn char_map(
        &mut self,
        v: Option<&Value>,
        global: &HashMap<char, Rgba>,
        at: &str,
    ) -> Res<HashMap<char, Rgba>> {
        let mut map = global.clone();
        if let Some(Value::Object(o)) = v {
            for (k, c) in o {
                let ch = k
                    .chars()
                    .next()
                    .ok_or_else(|| format!("{at}: empty key in colors"))?;
                let r = c
                    .as_str()
                    .ok_or_else(|| format!("{at}.colors.{k}: expected a colour"))?;
                map.insert(ch, self.rgba(r, &format!("{at}.colors.{k}"))?);
            }
        }
        Ok(map)
    }

    fn material(
        &mut self,
        shape: &Map<String, Value>,
        inherited: Option<&Material>,
        seed: u64,
        at: &str,
    ) -> Res<Material> {
        let (pattern, obj) = match shape.get("material") {
            Some(Value::String(p)) => (p.clone(), None),
            Some(Value::Object(o)) => (
                o.get("pattern")
                    .and_then(Value::as_str)
                    .unwrap_or("solid")
                    .to_owned(),
                Some(o),
            ),
            _ => (
                inherited.map_or("solid".to_owned(), |m| m.pattern.clone()),
                None,
            ),
        };
        if !crate::pixel::PATTERNS.contains(&pattern.as_str()) {
            return Err(format!(
                "{at}: unknown material \"{pattern}\" (use one of: {})",
                crate::pixel::PATTERNS.join(", ")
            ));
        }
        let get = |k: &str| obj.and_then(|o| o.get(k)).or(shape.get(k));
        let color = match get("color").and_then(Value::as_str) {
            Some(c) => self.rgb(c, at)?,
            None => inherited
                .map(|m| m.color)
                .ok_or_else(|| format!("{at}: missing \"color\" (a palette name or #hex)"))?,
        };
        let accent = match get("accent").and_then(Value::as_str) {
            Some(c) => Some(self.rgb(c, at)?),
            None => inherited.and_then(|m| m.accent),
        };
        Ok(Material {
            pattern,
            color,
            accent,
            border: get("border")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| inherited.map(|m| m.border.clone()))
                .unwrap_or_default(),
            noise: get("noise")
                .and_then(Value::as_f64)
                .map_or(inherited.map_or(1.0, |m| m.noise), |v| v as f32),
            seed,
        })
    }
}

/// A face texture request: an image (index into the unique images) and the
/// sub-rectangle of it the face shows, optionally mirrored horizontally.
#[derive(Clone, Copy)]
struct FaceRef {
    img: usize,
    sub: [usize; 4],
    flip: bool,
}

#[derive(Default)]
struct Images {
    list: Vec<Img>,
    index: HashMap<Img, usize>,
}

impl Images {
    fn add(&mut self, img: Img) -> usize {
        if let Some(i) = self.index.get(&img) {
            return *i;
        }
        self.list.push(img.clone());
        self.index.insert(img, self.list.len() - 1);
        self.list.len() - 1
    }
}

/// Texel size of a face of a box of `size`.
fn face_dims(dir: FaceDirection, s: [f64; 3]) -> (usize, usize) {
    let r = |v: f64| (v.abs().round() as usize).max(1);
    match dir {
        FaceDirection::North | FaceDirection::South => (r(s[0]), r(s[1])),
        FaceDirection::East | FaceDirection::West => (r(s[2]), r(s[1])),
        FaceDirection::Up | FaceDirection::Down => (r(s[0]), r(s[2])),
    }
}

/// A cube waiting for its texture: either box UV (painted faces) or
/// per-face references.
enum Pending {
    Box {
        element: usize,
        faces: [Option<Img>; 6],
        share: Option<String>,
    },
    Faces {
        element: usize,
        faces: [Option<FaceRef>; 6],
    },
}

struct Builder<'a> {
    project: &'a mut Project,
    colors: Colors<'a>,
    stats: Stats,
    seed: u64,
    counter: u64,
    box_uv: bool,
    kind: Kind,
    images: Images,
    pending: Vec<Pending>,
    art_colors: HashMap<char, Rgba>,
}

fn art_rows(v: &Value, at: &str) -> Res<Vec<String>> {
    v.as_array()
        .ok_or_else(|| format!("{at}: \"art\" must be a list of strings (rows of pixels)"))?
        .iter()
        .map(|r| {
            r.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{at}: art rows must be strings"))
        })
        .collect()
}

impl Builder<'_> {
    fn next_seed(&mut self, shape: &Map<String, Value>) -> u64 {
        self.counter += 1;
        shape
            .get("seed")
            .and_then(Value::as_u64)
            .unwrap_or(self.seed.wrapping_add(self.counter * 7919))
    }

    /// Paints the six faces of a box from its material, face overrides and art.
    fn paint_faces(
        &mut self,
        shape: &Map<String, Value>,
        size: [f64; 3],
        at: &str,
    ) -> Res<[Option<Img>; 6]> {
        let seed = self.next_seed(shape);
        let base = self.colors.material(shape, None, seed, at)?;
        let faces = shape.get("faces").and_then(Value::as_object);
        let mut out: [Option<Img>; 6] = Default::default();
        // Painted lighting: on by default for entities ("shading": "mob"/number/"none").
        let shading = match shape.get("shading") {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(1.0) as f32,
            Some(Value::String(s)) if s == "none" || s == "flat" => 0.0,
            Some(Value::String(_)) => 1.0,
            Some(Value::Bool(b)) => f32::from(u8::from(*b)),
            _ => {
                if self.kind == Kind::Entity {
                    1.0
                } else {
                    0.0
                }
            }
        };
        let belly = match shape.get("belly") {
            Some(Value::String(c)) => Some((self.colors.rgb(c, &format!("{at}.belly"))?, 0.3)),
            Some(Value::Object(o)) => {
                let c = o
                    .get("color")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{at}.belly: needs \"color\""))?;
                Some((
                    self.colors.rgb(c, &format!("{at}.belly"))?,
                    o.get("height").and_then(Value::as_f64).unwrap_or(0.3) as f32,
                ))
            }
            _ => None,
        };
        let mut markings: Vec<(String, [u8; 3], f32)> = Vec::new();
        let list = match shape.get("markings") {
            Some(Value::Array(a)) => a.clone(),
            Some(v @ Value::Object(_)) => vec![v.clone()],
            _ => Vec::new(),
        };
        for m in &list {
            let kind = m.get("type").and_then(Value::as_str).ok_or_else(|| {
                format!("{at}.markings: needs \"type\" (spots, bands, back, speckles, socks)")
            })?;
            let c = m
                .get("color")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{at}.markings: needs \"color\""))?;
            markings.push((
                kind.to_owned(),
                self.colors.rgb(c, &format!("{at}.markings"))?,
                m.get("amount").and_then(Value::as_f64).unwrap_or(1.0) as f32,
            ));
        }
        for (fi, dir) in FaceDirection::ALL.into_iter().enumerate() {
            let fat = format!("{at}.faces.{}", dir.key());
            let spec = faces.and_then(|f| f.get(dir.key()));
            if matches!(spec, Some(Value::Null)) {
                continue;
            }
            let (w, h) = face_dims(dir, size);
            let mut mat = base.clone();
            let mut art: Option<Art> = None;
            match spec {
                Some(Value::String(p)) => {
                    let mut o = Map::new();
                    o.insert("material".into(), json!(p));
                    mat = self.colors.material(&o, Some(&base), seed, &fat)?;
                }
                Some(Value::Object(o)) => {
                    if o.contains_key("material")
                        || o.contains_key("color")
                        || o.contains_key("accent")
                        || o.contains_key("border")
                    {
                        mat = self.colors.material(o, Some(&base), seed, &fat)?;
                    }
                    if let Some(a) = o.get("art") {
                        let rows = art_rows(a, &fat)?;
                        let map = self
                            .colors
                            .char_map(o.get("colors"), &self.art_colors, &fat)?;
                        let off = match o.get("at") {
                            Some(Value::Array(p)) if p.len() == 2 => {
                                (p[0].as_i64().unwrap_or(0), p[1].as_i64().unwrap_or(0))
                            }
                            _ => {
                                // Centered by default.
                                let aw = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0)
                                    as i64;
                                ((w as i64 - aw) / 2, (h as i64 - rows.len() as i64) / 2)
                            }
                        };
                        art = Some((rows, map, off));
                    }
                }
                _ => {}
            }
            // Same-size faces share their pixels (like a block using one texture on
            // every side), unless the spec asks for variation.
            let variant = if shape.get("vary_faces").and_then(Value::as_bool) == Some(true) {
                fi as u64
            } else {
                0
            };
            let transparent = shape.get("transparent").and_then(Value::as_bool) == Some(true);
            let mut img = if transparent {
                Img::new(w, h, [0, 0, 0, 0])
            } else {
                mat.paint(w, h, variant)
            };
            let facing = match dir {
                FaceDirection::Up => Facing::Top,
                FaceDirection::Down => Facing::Bottom,
                FaceDirection::East | FaceDirection::West => Facing::Side {
                    long: true,
                    back: false,
                },
                FaceDirection::North => Facing::Side {
                    long: false,
                    back: false,
                },
                FaceDirection::South => Facing::Side {
                    long: false,
                    back: true,
                },
            };
            for m in &markings {
                paint_markings(&mut img, facing, &m.0, m.1, m.2, seed + fi as u64)
                    .map_err(|e| format!("{at}.markings: {e}"))?;
            }
            if let Some((c, frac)) = belly {
                paint_belly(&mut img, facing, c, frac, seed + fi as u64);
            }
            if shading > 0.0 {
                mob_shading(&mut img, facing, shading);
            }
            if let Some((rows, map, off)) = art {
                draw_art(&mut img, &rows, &map, off).map_err(|e| format!("{fat}: {e}"))?;
            }
            out[fi] = Some(img);
        }
        Ok(out)
    }

    fn add_box(&mut self, shape: &Map<String, Value>, group: bb_core::Uuid, at: &str) -> Res<()> {
        let (from, to) = match (
            vec3(shape.get("from"), &format!("{at}.from"))?,
            vec3(shape.get("to"), &format!("{at}.to"))?,
        ) {
            (Some(f), Some(t)) => (f, t),
            _ => {
                let c = req3(shape, "center", at).map_err(|_| {
                    format!("{at}: a box needs \"from\"+\"to\" or \"center\"+\"size\"")
                })?;
                let s = req3(shape, "size", at)?;
                (
                    [0, 1, 2].map(|i| c[i] - s[i] / 2.0),
                    [0, 1, 2].map(|i| c[i] + s[i] / 2.0),
                )
            }
        };
        let (from, to) = (
            [0, 1, 2].map(|i| from[i].min(to[i])),
            [0, 1, 2].map(|i| from[i].max(to[i])),
        );
        let size = [0, 1, 2].map(|i| to[i] - from[i]);
        if size.iter().any(|s| (s - s.round()).abs() > 1e-6) {
            self.stats.warnings.push(format!(
                "{at}: size {size:?} is not whole pixels; Minecraft models use whole-pixel boxes (textures stay 1 texel per unit)"
            ));
        }
        if size.iter().any(|s| *s < 0.01) && !shape.contains_key("faces") {
            // Flat boxes are fine (planes), keep going.
        }
        let center = [0, 1, 2].map(|i| (from[i] + to[i]) / 2.0);
        let rotation = vec3(shape.get("rotation"), &format!("{at}.rotation"))?.unwrap_or([0.0; 3]);
        let origin = vec3(shape.get("origin"), &format!("{at}.origin"))?.unwrap_or(center);
        let mirrored = shape.get("_mirrored").and_then(Value::as_bool) == Some(true);
        let name = shape
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("cube")
            .to_owned();
        let mut cube = Cube {
            name,
            from,
            to,
            origin,
            rotation,
            inflate: opt_num(shape, "inflate", 0.0, at)?,
            box_uv: self.box_uv,
            mirror_uv: self.box_uv && mirrored,
            ..Default::default()
        };
        cube.color = (self.counter % 8) as i64;
        let id = self.project.add_element(Element::Cube(cube), Some(group));
        let index = self
            .project
            .elements
            .iter()
            .position(|e| e.uuid() == id)
            .unwrap_or(0);
        self.stats.cubes += 1;
        self.stats.triangles += 12;
        // Mirrored copies reuse the original's texture region (classic MC legs).
        let key = format!(
            "{}|{:?}",
            shape.get("_key").and_then(Value::as_str).unwrap_or(""),
            size
        );
        let faces = self.paint_faces(shape, size, at)?;
        if self.box_uv {
            self.pending.push(Pending::Box {
                element: index,
                faces,
                share: shape.get("_key").map(|_| key),
            });
        } else {
            let mut refs: [Option<FaceRef>; 6] = Default::default();
            for (i, f) in faces.into_iter().enumerate() {
                if let Some(img) = f {
                    let (w, h) = (img.w, img.h);
                    let idx = self.images.add(img);
                    refs[i] = Some(FaceRef {
                        img: idx,
                        sub: [0, 0, w, h],
                        flip: false,
                    });
                }
            }
            self.pending.push(Pending::Faces {
                element: index,
                faces: refs,
            });
        }
        Ok(())
    }

    /// Extrudes ASCII pixel art into 1-texel-deep boxes, one per horizontal
    /// run of pixels, textured from the sprite (Minecraft's item/generated).
    fn add_sprite(
        &mut self,
        shape: &Map<String, Value>,
        group: bb_core::Uuid,
        at: &str,
    ) -> Res<()> {
        let rows = art_rows(
            shape
                .get("art")
                .ok_or_else(|| format!("{at}: a sprite needs \"art\""))?,
            at,
        )?;
        let map = self
            .colors
            .char_map(shape.get("colors"), &self.art_colors, at)?;
        let w = rows.iter().map(|r| r.chars().count()).max().unwrap_or(0);
        let h = rows.len();
        if w == 0 || h == 0 {
            return Err(format!("{at}: empty sprite"));
        }
        let mut img = Img::new(w, h, [0, 0, 0, 0]);
        draw_art(&mut img, &rows, &map, (0, 0)).map_err(|e| format!("{at}: {e}"))?;
        let depth = opt_num(shape, "thickness", 1.0, at)?;
        let px = opt_num(shape, "pixel", 1.0, at)?;
        // `at`: position of the sprite's bottom-left-front corner; items default to
        // the middle of the block (x 0..16, y 0..16, z 7.5..8.5).
        let origin = vec3(shape.get("at"), &format!("{at}.at"))?.unwrap_or([
            if self.kind == Kind::Entity {
                -(w as f64) * px / 2.0
            } else {
                8.0 - w as f64 * px / 2.0
            },
            if self.kind == Kind::Entity {
                0.0
            } else {
                8.0 - h as f64 * px / 2.0
            },
            if self.kind == Kind::Entity {
                -depth / 2.0
            } else {
                8.0 - depth / 2.0
            },
        ]);
        let rotation = vec3(shape.get("rotation"), &format!("{at}.rotation"))?.unwrap_or([0.0; 3]);
        let pivot = vec3(shape.get("origin"), &format!("{at}.origin"))?.unwrap_or([
            origin[0] + w as f64 * px / 2.0,
            origin[1] + h as f64 * px / 2.0,
            origin[2] + depth / 2.0,
        ]);
        let sprite = self.images.add(img.clone());
        let name = shape
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("sprite")
            .to_owned();
        let mut count = 0;
        for y in 0..h {
            let mut x = 0;
            while x < w {
                if img.get(x, y)[3] == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < w && img.get(x, y)[3] != 0 {
                    x += 1;
                }
                let (x0, x1) = (start, x);
                let top = origin[1] + (h - y) as f64 * px;
                let cube = Cube {
                    name: format!("{name}_{count}"),
                    from: [origin[0] + x0 as f64 * px, top - px, origin[2]],
                    to: [origin[0] + x1 as f64 * px, top, origin[2] + depth],
                    origin: pivot,
                    rotation,
                    box_uv: false,
                    ..Default::default()
                };
                let id = self.project.add_element(Element::Cube(cube), Some(group));
                let index = self
                    .project
                    .elements
                    .iter()
                    .position(|e| e.uuid() == id)
                    .unwrap_or(0);
                let run = x1 - x0;
                let r = |sub: [usize; 4], flip: bool| {
                    Some(FaceRef {
                        img: sprite,
                        sub,
                        flip,
                    })
                };
                let mut faces: [Option<FaceRef>; 6] = Default::default();
                // Like builtin/generated: the south face (+Z, the side the game
                // shows in inventories) reads normally, the north face mirrored.
                faces[FaceDirection::South.index()] = r([x0, y, run, 1], false);
                faces[FaceDirection::North.index()] = r([x0, y, run, 1], true);
                faces[FaceDirection::Up.index()] = r([x0, y, run, 1], false);
                faces[FaceDirection::Down.index()] = r([x0, y, run, 1], false);
                faces[FaceDirection::West.index()] = r([x0, y, 1, 1], false);
                faces[FaceDirection::East.index()] = r([x1 - 1, y, 1, 1], false);
                // Hide faces covered by the neighbouring rows (fewer faces, like MC).
                if y > 0 && (x0..x1).all(|i| img.get(i, y - 1)[3] != 0) {
                    faces[FaceDirection::Up.index()] = None;
                }
                if y + 1 < h && (x0..x1).all(|i| img.get(i, y + 1)[3] != 0) {
                    faces[FaceDirection::Down.index()] = None;
                }
                self.pending.push(Pending::Faces {
                    element: index,
                    faces,
                });
                self.stats.cubes += 1;
                self.stats.triangles += 12;
                count += 1;
            }
        }
        Ok(())
    }
}

fn check_java_rotation(c: &Cube, at: &str) -> Res<()> {
    let axes: Vec<f64> = c
        .rotation
        .iter()
        .copied()
        .filter(|r| r.abs() > 1e-9)
        .collect();
    if axes.len() > 1 {
        return Err(format!(
            "{at}: Java block/item models rotate a box on one axis only (got {:?}); use one axis or kind \"entity\"",
            c.rotation
        ));
    }
    if let Some(r) = axes.first()
        && ![-45.0, -22.5, 22.5, 45.0]
            .iter()
            .any(|v| (v - r).abs() < 1e-6)
    {
        return Err(format!(
            "{at}: Java models only allow box rotations of -45, -22.5, 22.5 or 45 degrees (got {r})"
        ));
    }
    Ok(())
}

// --------------------------------------------------------- animation presets --

fn bone_names(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn pivot_of(project: &Project, name: &str) -> Option<[f64; 3]> {
    project
        .groups
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case(name))
        .map(|g| g.origin)
}

fn kf(times: &[f64], values: &[[f64; 3]]) -> Value {
    let mut m = Map::new();
    for (t, v) in times.iter().zip(values) {
        let r = |x: f64| (x * 100.0).round() / 100.0;
        m.insert(format!("{}", r(*t)), json!([r(v[0]), r(v[1]), r(v[2])]));
    }
    Value::Object(m)
}

/// Swing keyframes for a limb: +A, -A, +A (phase 0) or the opposite (phase 1).
fn swing(len: f64, amp: f64, opposite: bool, axis: usize) -> Value {
    let s = if opposite { -1.0 } else { 1.0 };
    let mut a = [0.0; 3];
    let mut b = [0.0; 3];
    a[axis] = amp * s;
    b[axis] = -amp * s;
    kf(&[0.0, len / 2.0, len], &[a, b, a])
}

/// Expands `"preset"` animations into keyframes (merged under explicit `bones`).
pub fn expand_preset(
    project: &Project,
    anim: &Map<String, Value>,
    at: &str,
) -> Res<Map<String, Value>> {
    let Some(preset) = anim.get("preset").and_then(Value::as_str) else {
        return Ok(anim.clone());
    };
    let mut out = anim.clone();
    let mut bones = Map::new();
    let speed = anim
        .get("speed")
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(0.05);
    let amp_scale = anim.get("amplitude").and_then(Value::as_f64).unwrap_or(1.0);
    let legs = bone_names(anim.get("legs"));
    let arms = bone_names(anim.get("arms"));
    let wings = bone_names(anim.get("wings"));
    let tail = bone_names(anim.get("tail"));
    let ears = bone_names(anim.get("ears"));
    let fins = bone_names(anim.get("fins"));
    let axis = match anim.get("axis").and_then(Value::as_str) {
        Some("y") => 1,
        Some("z") => 2,
        _ => 0,
    };
    let head = bone_names(anim.get("head")).into_iter().next();
    let body = bone_names(anim.get("body")).into_iter().next();
    let targets = bone_names(anim.get("bones").filter(|b| b.is_string() || b.is_array()));
    for n in legs
        .iter()
        .chain(&ears)
        .chain(&fins)
        .chain(&arms)
        .chain(&wings)
        .chain(&tail)
        .chain(head.iter())
        .chain(body.iter())
        .chain(&targets)
    {
        if pivot_of(project, n).is_none() {
            return Err(format!(
                "{at}: preset \"{preset}\" refers to \"{n}\", which is not a part (parts: {})",
                project
                    .groups
                    .iter()
                    .map(|g| g.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let side = |n: &str| pivot_of(project, n).map_or(0.0, |p| p[0]);
    let mean_z = if legs.is_empty() {
        0.0
    } else {
        legs.iter()
            .filter_map(|l| pivot_of(project, l))
            .map(|p| p[2])
            .sum::<f64>()
            / legs.len() as f64
    };
    let front = |n: &str| pivot_of(project, n).is_some_and(|p| p[2] < mean_z - 0.01);
    let mut length = anim.get("length").and_then(Value::as_f64).unwrap_or(0.0);
    let mut loop_mode = json!(true);
    match preset {
        "walk" | "run" => {
            let run = preset == "run";
            length = if length > 0.0 {
                length
            } else if run {
                0.6
            } else {
                1.0
            } / speed;
            let quad = legs.len() >= 4;
            let amp = if run {
                50.0
            } else if quad {
                30.0
            } else {
                35.0
            } * amp_scale;
            for l in &legs {
                // Quadrupeds move diagonal pairs together; bipeds alternate sides.
                let opposite = if quad {
                    front(l) != (side(l) > 0.0)
                } else {
                    side(l) > 0.0
                };
                bones.insert(
                    l.clone(),
                    json!({"rotation": swing(length, amp, opposite, axis)}),
                );
            }
            for a in &arms {
                bones.insert(
                    a.clone(),
                    json!({"rotation": swing(length, amp * 0.8, side(a) <= 0.0, 0)}),
                );
            }
            let bob = if run { 1.0 } else { 0.5 } * amp_scale;
            if let Some(b) = &body {
                let t = [0.0, length / 4.0, length / 2.0, length * 0.75, length];
                bones.insert(
                    b.clone(),
                    json!({"position": kf(&t, &[[0.0; 3], [0.0, bob, 0.0], [0.0; 3], [0.0, bob, 0.0], [0.0; 3]])}),
                );
            }
            if let Some(h) = &head {
                let t = [0.0, length / 4.0, length / 2.0, length * 0.75, length];
                let n = if run { -4.0 } else { -2.5 };
                bones.insert(h.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [n, 0.0, 0.0], [0.0; 3], [n, 0.0, 0.0], [0.0; 3]])}));
            }
            // Secondary motion: ears lag behind each step.
            for e in &ears {
                let t = [0.0, length * 0.35, length * 0.6, length * 0.85, length];
                let a = if run { 14.0 } else { 8.0 } * amp_scale;
                bones.insert(e.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [-a, 0.0, 0.0], [0.0; 3], [-a, 0.0, 0.0], [0.0; 3]])}));
            }
            // Bipeds sway their hips a little from side to side.
            if !quad
                && !legs.is_empty()
                && let Some(b) = &body
                && let Some(Value::Object(m)) = bones.get_mut(b)
            {
                let a = 2.0 * amp_scale;
                m.insert(
                    "rotation".into(),
                    kf(
                        &[0.0, length / 4.0, length * 0.75, length],
                        &[[0.0; 3], [0.0, 0.0, a], [0.0, 0.0, -a], [0.0; 3]],
                    ),
                );
            }
            for (i, t) in tail.iter().enumerate() {
                let lag = (i as f64 + 1.0) * 0.08 * length;
                let a = 12.0 * amp_scale;
                let times = [
                    0.0,
                    (length / 4.0 + lag) % length,
                    (length * 0.75 + lag) % length,
                    length,
                ];
                let mut pairs: Vec<(f64, [f64; 3])> = vec![
                    (0.0, [0.0, 0.0, 0.0]),
                    (times[1], [0.0, a, 0.0]),
                    (times[2], [0.0, -a, 0.0]),
                    (length, [0.0, 0.0, 0.0]),
                ];
                pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
                let (ts, vs): (Vec<f64>, Vec<[f64; 3]>) = pairs.into_iter().unzip();
                bones.insert(t.clone(), json!({"rotation": kf(&ts, &vs)}));
            }
        }
        "idle" => {
            length = if length > 0.0 { length } else { 3.0 } / speed;
            let t3 = [0.0, length / 2.0, length];
            if let Some(b) = &body {
                bones.insert(b.clone(), json!({"scale": kf(&t3, &[[1.0; 3], [1.0, 1.0 + 0.02 * amp_scale, 1.0], [1.0; 3]])}));
            }
            if let Some(h) = &head {
                let t = [0.0, length * 0.3, length * 0.65, length];
                let a = 8.0 * amp_scale;
                bones.insert(h.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [2.0, a, 0.0], [-1.5, -a * 0.8, 0.0], [0.0; 3]])}));
            }
            for a in &arms {
                let s = if side(a) > 0.0 { 1.0 } else { -1.0 };
                bones.insert(a.clone(), json!({"rotation": kf(&t3, &[[0.0; 3], [0.0, 0.0, 3.0 * s * amp_scale], [0.0; 3]])}));
            }
            for (i, t) in tail.iter().enumerate() {
                let a = 10.0 * amp_scale;
                let o = i as f64 * 0.15 * length;
                bones.insert(t.clone(), json!({"rotation": kf(&[0.0, (length / 2.0 + o).min(length * 0.9), length], &[[0.0, -a, 0.0], [0.0, a, 0.0], [0.0, -a, 0.0]])}));
            }
            for w in &wings {
                let s = if side(w) > 0.0 { 1.0 } else { -1.0 };
                bones.insert(w.clone(), json!({"rotation": kf(&t3, &[[0.0; 3], [0.0, 0.0, 6.0 * s * amp_scale], [0.0; 3]])}));
            }
            // A quick ear flick now and then (one ear leads the other).
            for (i, e) in ears.iter().enumerate() {
                let s = if side(e) > 0.0 { 1.0 } else { -1.0 };
                let st = length * (0.55 + 0.05 * i as f64);
                let t = [0.0, st, st + 0.08, st + 0.16, st + 0.24, length];
                let a = 18.0 * amp_scale;
                bones.insert(e.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [0.0; 3], [-a, 0.0, a * 0.5 * s], [0.0; 3], [-a * 0.5, 0.0, 0.0], [0.0; 3]])}));
            }
            for f in &fins {
                let s = if side(f) > 0.0 { 1.0 } else { -1.0 };
                bones.insert(f.clone(), json!({"rotation": kf(&t3, &[[0.0; 3], [0.0, 0.0, 10.0 * s * amp_scale], [0.0; 3]])}));
            }
        }
        "fly" => {
            length = if length > 0.0 { length } else { 0.5 } / speed;
            let a = 40.0 * amp_scale;
            for w in &wings {
                let s = if side(w) > 0.0 { 1.0 } else { -1.0 };
                bones.insert(w.clone(), json!({"rotation": kf(&[0.0, length / 2.0, length], &[[0.0, 0.0, a * s], [0.0, 0.0, -a * 0.6 * s], [0.0, 0.0, a * s]])}));
            }
            if let Some(b) = &body {
                bones.insert(b.clone(), json!({"position": kf(&[0.0, length / 2.0, length], &[[0.0, 0.0, 0.0], [0.0, 0.8 * amp_scale, 0.0], [0.0, 0.0, 0.0]])}));
            }
            for l in &legs {
                bones.insert(l.clone(), json!({"rotation": [25, 0, 0]}));
            }
        }
        "attack" => {
            length = if length > 0.0 { length } else { 0.6 } / speed;
            loop_mode = json!(false);
            let t = [0.0, length * 0.25, length * 0.5, length];
            // Anticipation (wind-up), a fast strike that overshoots, then settle.
            let t5 = [0.0, length * 0.3, length * 0.42, length * 0.6, length];
            if let Some(a) = arms.iter().find(|a| side(a) > 0.0).or(arms.first()) {
                let k = amp_scale;
                bones.insert(a.clone(), json!({"rotation": kf(&t5, &[[0.0; 3], [150.0 * k, 0.0, -10.0], [-20.0 * k, 0.0, 5.0], [10.0 * k, 0.0, 0.0], [0.0; 3]])}));
            }
            if let Some(b) = &body {
                let k = amp_scale;
                bones.insert(b.clone(), json!({"rotation": kf(&t5, &[[0.0; 3], [4.0, 12.0 * k, 0.0], [-8.0 * k, -10.0 * k, 0.0], [-2.0, -3.0, 0.0], [0.0; 3]])}));
            }
            if let Some(h) = &head
                && arms.is_empty()
            {
                bones.insert(h.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [-15.0, 0.0, 0.0], [20.0 * amp_scale, 0.0, 0.0], [0.0; 3]]), "position": kf(&t, &[[0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, -2.0], [0.0; 3]])}));
            }
        }
        "look" => {
            length = if length > 0.0 { length } else { 5.0 } / speed;
            if let Some(h) = &head {
                let a = 35.0 * amp_scale;
                let t = [
                    0.0,
                    length * 0.2,
                    length * 0.4,
                    length * 0.6,
                    length * 0.8,
                    length,
                ];
                bones.insert(h.clone(), json!({"rotation": kf(&t, &[[0.0; 3], [0.0, a, 0.0], [0.0, a, 0.0], [0.0, -a, 0.0], [0.0, -a, 0.0], [0.0; 3]])}));
            }
        }
        "spin" | "bob" | "showcase" => {
            length = if length > 0.0 { length } else { 4.0 } / speed;
            let list = if targets.is_empty() {
                body.iter().cloned().collect::<Vec<_>>()
            } else {
                targets.clone()
            };
            if list.is_empty() {
                return Err(format!(
                    "{at}: preset \"{preset}\" needs \"bones\" (or \"body\")"
                ));
            }
            for b in list {
                let mut m = Map::new();
                if preset != "bob" {
                    m.insert(
                        "rotation".into(),
                        json!({"0": {"value": [0, 0, 0], "interpolation": "linear"}, format!("{}", length): {"value": [0, 360, 0], "interpolation": "linear"}}),
                    );
                }
                if preset != "spin" {
                    let a = 1.5 * amp_scale;
                    m.insert(
                        "position".into(),
                        kf(
                            &[0.0, length / 2.0, length],
                            &[[0.0; 3], [0.0, a, 0.0], [0.0; 3]],
                        ),
                    );
                }
                bones.insert(b, Value::Object(m));
            }
        }
        "swing" => {
            length = if length > 0.0 { length } else { 0.7 } / speed;
            loop_mode = json!(false);
            let list = if targets.is_empty() {
                arms.clone()
            } else {
                targets.clone()
            };
            for b in list {
                let t = [0.0, length * 0.25, length * 0.5, length];
                bones.insert(b, json!({"rotation": kf(&t, &[[0.0; 3], [-35.0 * amp_scale, 0.0, 10.0], [95.0 * amp_scale, 0.0, -15.0], [0.0; 3]])}));
            }
        }
        "hop" => {
            length = if length > 0.0 { length } else { 1.0 } / speed;
            let b = body
                .clone()
                .or_else(|| targets.first().cloned())
                .ok_or_else(|| format!("{at}: preset \"hop\" needs \"body\""))?;
            let t = [
                0.0,
                length * 0.15,
                length * 0.45,
                length * 0.75,
                length * 0.85,
                length,
            ];
            let a = amp_scale;
            bones.insert(
                b,
                json!({
                    "scale": kf(&t, &[[1.0; 3], [1.0 + 0.2 * a, 1.0 - 0.2 * a, 1.0 + 0.2 * a], [1.0 - 0.08 * a, 1.0 + 0.15 * a, 1.0 - 0.08 * a], [1.0; 3], [1.0 + 0.15 * a, 1.0 - 0.15 * a, 1.0 + 0.15 * a], [1.0; 3]]),
                    "position": kf(&t, &[[0.0; 3], [0.0; 3], [0.0, 6.0 * a, 0.0], [0.0; 3], [0.0; 3], [0.0; 3]])
                }),
            );
        }
        "graze" | "eat" => {
            length = if length > 0.0 { length } else { 3.0 } / speed;
            let h = head
                .clone()
                .ok_or_else(|| format!("{at}: preset \"graze\" needs \"head\""))?;
            // Head goes down to the grass, nibbles twice, comes back up.
            let t = [
                0.0,
                length * 0.2,
                length * 0.35,
                length * 0.45,
                length * 0.55,
                length * 0.65,
                length * 0.85,
                length,
            ];
            let d = 55.0 * amp_scale;
            bones.insert(h, json!({"rotation": kf(&t, &[[0.0; 3], [d, 0.0, 0.0], [d - 8.0, 0.0, 0.0], [d, 0.0, 0.0], [d - 8.0, 0.0, 0.0], [d, 0.0, 0.0], [0.0; 3], [0.0; 3]])}));
            if let Some(b) = &body {
                bones.insert(b.clone(), json!({"rotation": kf(&[0.0, length * 0.2, length * 0.65, length * 0.85], &[[0.0; 3], [3.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0; 3]])}));
            }
            for t in &tail {
                let a = 12.0 * amp_scale;
                bones.insert(t.clone(), json!({"rotation": kf(&[0.0, length * 0.25, length * 0.5, length * 0.75, length], &[[0.0; 3], [0.0, a, 0.0], [0.0, -a, 0.0], [0.0, a, 0.0], [0.0; 3]])}));
            }
        }
        "wag" => {
            length = if length > 0.0 { length } else { 0.5 } / speed;
            let list = if tail.is_empty() {
                targets.clone()
            } else {
                tail.clone()
            };
            if list.is_empty() {
                return Err(format!("{at}: preset \"wag\" needs \"tail\""));
            }
            for (i, t) in list.iter().enumerate() {
                let a = (25.0 + 10.0 * i as f64) * amp_scale;
                let lag = 0.1 * i as f64 * length;
                bones.insert(t.clone(), json!({"rotation": kf(&[0.0, length * 0.25 + lag, length * 0.75 + lag, length], &[[0.0; 3], [0.0, a, 0.0], [0.0, -a, 0.0], [0.0; 3]])}));
            }
        }
        "swim" => {
            length = if length > 0.0 { length } else { 1.0 } / speed;
            let b = body
                .clone()
                .or_else(|| targets.first().cloned())
                .ok_or_else(|| format!("{at}: preset \"swim\" needs \"body\""))?;
            let a = 10.0 * amp_scale;
            let t = [0.0, length / 4.0, length / 2.0, length * 0.75, length];
            bones.insert(b, json!({"rotation": kf(&t, &[[0.0; 3], [0.0, a, 0.0], [0.0; 3], [0.0, -a, 0.0], [0.0; 3]]), "position": kf(&[0.0, length / 2.0, length], &[[0.0; 3], [0.0, 0.4 * amp_scale, 0.0], [0.0; 3]])}));
            // The tail whips opposite to the body, a beat late.
            for (i, tl) in tail.iter().enumerate() {
                let ta = (25.0 + 8.0 * i as f64) * amp_scale;
                bones.insert(tl.clone(), json!({"rotation": kf(&t, &[[0.0, -ta * 0.5, 0.0], [0.0, -ta, 0.0], [0.0, ta * 0.5, 0.0], [0.0, ta, 0.0], [0.0, -ta * 0.5, 0.0]])}));
            }
            for f in &fins {
                let s = if side(f) > 0.0 { 1.0 } else { -1.0 };
                bones.insert(f.clone(), json!({"rotation": kf(&[0.0, length / 2.0, length], &[[0.0, 0.0, 0.0], [0.0, 0.0, 25.0 * s * amp_scale], [0.0, 0.0, 0.0]])}));
            }
        }
        "sit" => {
            length = if length > 0.0 { length } else { 0.6 } / speed;
            loop_mode = json!("hold");
            let b = body
                .clone()
                .ok_or_else(|| format!("{at}: preset \"sit\" needs \"body\""))?;
            bones.insert(b, json!({"rotation": kf(&[0.0, length], &[[0.0; 3], [-20.0 * amp_scale, 0.0, 0.0]]), "position": kf(&[0.0, length], &[[0.0; 3], [0.0, -3.0 * amp_scale, 0.0]])}));
            for l in &legs {
                let r = if front(l) { 20.0 } else { -70.0 };
                bones.insert(
                    l.clone(),
                    json!({"rotation": kf(&[0.0, length], &[[0.0; 3], [r * amp_scale, 0.0, 0.0]])}),
                );
            }
            if let Some(h) = &head {
                bones.insert(
                    h.clone(),
                    json!({"rotation": kf(&[0.0, length], &[[0.0; 3], [15.0, 0.0, 0.0]])}),
                );
            }
        }
        "death" => {
            length = if length > 0.0 { length } else { 1.0 } / speed;
            loop_mode = json!("hold");
            let b = body
                .clone()
                .or_else(|| targets.first().cloned())
                .ok_or_else(|| format!("{at}: preset \"death\" needs \"body\""))?;
            bones.insert(b, json!({"rotation": kf(&[0.0, length * 0.6, length], &[[0.0; 3], [0.0, 0.0, 95.0], [0.0, 0.0, 90.0]])}));
        }
        other => {
            return Err(format!(
                "{at}: unknown preset \"{other}\" (walk, run, idle, fly, attack, look, graze, wag, swim, sit, spin, bob, showcase, swing, hop, death)"
            ));
        }
    }
    // Explicit bone channels override the preset's.
    if let Some(Value::Object(extra)) = anim.get("bones") {
        for (k, v) in extra {
            match (bones.get_mut(k), v) {
                (Some(Value::Object(existing)), Value::Object(ch)) => {
                    for (c, val) in ch {
                        existing.insert(c.clone(), val.clone());
                    }
                }
                _ => {
                    bones.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out.insert("bones".into(), Value::Object(bones));
    out.insert("length".into(), json!(length));
    if !anim.contains_key("loop") {
        out.insert("loop".into(), loop_mode);
    }
    Ok(out)
}

// --------------------------------------------------------------- build --

pub fn build(original: &Value) -> Res<(Project, Palette, Stats)> {
    let expanded = crate::templates::expand(original)?;
    let spec = &expanded;
    let root = spec.as_object().ok_or("the spec must be a JSON object")?;
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("model")
        .to_owned();
    let model_id: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let kind = match root.get("kind").and_then(Value::as_str).unwrap_or("entity") {
        "block" => Kind::Block,
        "item" | "tool" | "weapon" => Kind::Item,
        "entity" | "mob" | "creature" => Kind::Entity,
        other => return Err(format!("unknown kind \"{other}\" (block, item, entity)")),
    };
    let edition = root
        .get("edition")
        .and_then(Value::as_str)
        .unwrap_or(if kind == Kind::Entity {
            "bedrock"
        } else {
            "java"
        });
    let format = match (kind, edition) {
        (Kind::Block | Kind::Item, "java") => "java_block",
        (Kind::Block, "bedrock") => "bedrock_block",
        (Kind::Item, "bedrock") | (Kind::Entity, "bedrock") => "bedrock",
        (Kind::Entity, "java") => "modded_entity",
        (_, other) => return Err(format!("unknown edition \"{other}\" (java, bedrock)")),
    };
    let box_uv = kind == Kind::Entity && root.get("uv").and_then(Value::as_str) != Some("per_face");

    let mut project = Project::new(format);
    project.name = name.clone();
    project.meta.box_uv = box_uv;
    project
        .extra
        .insert("model_identifier".into(), json!(model_id));
    let mut palette = Palette::default();
    if let Some(p) = root.get("palette") {
        for (n, c) in p
            .as_object()
            .ok_or("\"palette\" must be an object like {\"steel\": \"#c8ccd4\"}")?
        {
            let text = c
                .as_str()
                .ok_or_else(|| format!("palette.{n}: expected a colour string"))?;
            palette.set(
                n,
                parse_color(text).ok_or_else(|| {
                    format!("palette.{n}: \"{text}\" is not a colour (use #rrggbb)")
                })?,
            );
        }
    }
    let parts_v = root
        .get("parts")
        .and_then(Value::as_array)
        .ok_or("the spec needs \"parts\": [{\"name\": ..., \"shapes\": [...]}]")?;
    // Tag original shapes so mirrored copies can share their texture region.
    let mut parts_tagged = parts_v.clone();
    for (pi, p) in parts_tagged.iter_mut().enumerate() {
        if let Some(Value::Array(shapes)) = p.get_mut("shapes") {
            for (si, s) in shapes.iter_mut().enumerate() {
                if let Value::Object(o) = s {
                    o.entry("_key")
                        .or_insert_with(|| json!(format!("{pi}:{si}")));
                }
            }
        }
    }
    let parts = expand_parts(&parts_tagged)?;

    let mut stats;
    let mut groups = HashMap::new();
    {
        let mut b = Builder {
            project: &mut project,
            colors: Colors {
                palette: &mut palette,
            },
            stats: Stats::default(),
            seed: root.get("seed").and_then(Value::as_u64).unwrap_or(1),
            counter: 0,
            box_uv,
            kind,
            images: Images::default(),
            pending: Vec::new(),
            art_colors: HashMap::new(),
        };
        b.art_colors = b
            .colors
            .char_map(root.get("colors"), &HashMap::new(), "colors")?;
        for (i, part) in parts.iter().enumerate() {
            let pname = part["name"].as_str().unwrap_or("part").to_owned();
            let at = format!("parts[{i}] ({pname})");
            if groups.contains_key(&pname) {
                return Err(format!("{at}: duplicate part name \"{pname}\""));
            }
            let group = Group {
                name: pname.clone(),
                origin: vec3(
                    part.get("pivot").or(part.get("origin")),
                    &format!("{at}.pivot"),
                )?
                .unwrap_or([0.0; 3]),
                rotation: vec3(part.get("rotation"), &format!("{at}.rotation"))?
                    .unwrap_or([0.0; 3]),
                color: (i % 8) as i64,
                ..Default::default()
            };
            let id = b.project.add_group(group, None);
            groups.insert(pname, id);
        }
        for (i, part) in parts.iter().enumerate() {
            let pname = part["name"].as_str().unwrap_or("part");
            if let Some(parent) = part.get("parent").and_then(Value::as_str) {
                let pid = *groups.get(parent).ok_or_else(|| {
                    format!("parts[{i}] ({pname}): parent \"{parent}\" is not a part name")
                })?;
                let id = groups[pname];
                let mut cur = Some(pid);
                while let Some(c) = cur {
                    if c == id {
                        return Err(format!(
                            "parts[{i}] ({pname}): parent chain loops back to itself"
                        ));
                    }
                    cur = b.project.parent_of(c);
                }
                b.project.move_node(id, Some(pid), None);
            }
        }
        for (i, part) in parts.iter().enumerate() {
            let pname = part["name"].as_str().unwrap_or("part");
            let at = format!("parts[{i}] ({pname})");
            let gid = groups[pname];
            let shapes = part
                .get("shapes")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for (si, s) in shapes.iter().enumerate() {
                let sat = format!("{at}.shapes[{si}]");
                let so = s
                    .as_object()
                    .ok_or_else(|| format!("{sat}: expected an object"))?;
                let t = so.get("type").and_then(Value::as_str).unwrap_or("box");
                match t {
                    "box" | "cube" => {
                        b.add_box(so, gid, &sat)?;
                        if so.get("mirror_x").and_then(Value::as_bool) == Some(true) {
                            let m = crate::spec::mirror_shape(so);
                            b.add_box(&m, gid, &format!("{sat} (mirrored)"))?;
                        }
                    }
                    "sprite" | "item_sprite" => b.add_sprite(so, gid, &sat)?,
                    other => {
                        return Err(format!(
                            "{sat}: \"{other}\" is not a Minecraft shape: use \"box\" (all Minecraft models are boxes) or \"sprite\" (extruded pixel art, for items)"
                        ));
                    }
                }
            }
        }
        // ---- texture atlas ----
        let mut sizes: Vec<(usize, usize)> = Vec::new();
        let mut box_slot: Vec<Option<usize>> = Vec::new();
        let mut shared: HashMap<String, usize> = HashMap::new();
        for p in &b.pending {
            match p {
                Pending::Box { element, share, .. } => {
                    let mirrored =
                        matches!(&b.project.elements[*element], Element::Cube(c) if c.mirror_uv);
                    let reuse = match share {
                        Some(k) if mirrored => shared.get(k).copied(),
                        _ => None,
                    };
                    if let Some(slot) = reuse {
                        box_slot.push(Some(slot));
                    } else if let Element::Cube(c) = &b.project.elements[*element] {
                        let s = c.size().map(|v| v.abs().floor().max(0.0) as usize);
                        sizes.push(((2 * (s[2] + s[0])).max(1), (s[2] + s[1]).max(1)));
                        let slot = sizes.len() - 1;
                        if let Some(k) = share
                            && !mirrored
                        {
                            shared.insert(k.clone(), slot);
                        }
                        box_slot.push(Some(slot));
                    } else {
                        box_slot.push(None);
                    }
                }
                Pending::Faces { .. } => box_slot.push(None),
            }
        }
        let image_base = sizes.len();
        for img in &b.images.list {
            sizes.push((img.w, img.h));
        }
        let min = root
            .get("texture_size")
            .and_then(Value::as_u64)
            .unwrap_or(16) as usize;
        let (aw, ah, pos) = pack(&sizes, min);
        let mut atlas = Atlas::new(aw, ah);
        for (i, img) in b.images.list.iter().enumerate() {
            let (x, y) = pos[image_base + i];
            atlas.blit(
                img,
                [x as f64, y as f64, (x + img.w) as f64, (y + img.h) as f64],
            );
        }
        let texture = Texture {
            name: format!("{model_id}.png"),
            ..Default::default()
        };
        let tex_id = texture.uuid;
        let mut painted_slots = std::collections::HashSet::new();
        for (pi, p) in b.pending.iter().enumerate() {
            match p {
                Pending::Box { element, faces, .. } => {
                    let Some(slot) = box_slot[pi] else { continue };
                    let (x, y) = pos[slot];
                    if let Element::Cube(c) = &mut b.project.elements[*element] {
                        c.uv_offset = [x as f64, y as f64];
                        c.apply_box_uv();
                        let layout = c.box_uv_layout();
                        for (fi, f) in faces.iter().enumerate() {
                            let face = &mut c.faces[fi];
                            match f {
                                Some(_) => face.texture = FaceTexture::Texture(tex_id),
                                None => face.texture = FaceTexture::Disabled,
                            }
                        }
                        // Mirrored copies show the original's pixels.
                        if !c.mirror_uv || painted_slots.insert(slot) {
                            if c.mirror_uv {
                                // A mirrored copy without an original: paint unmirrored.
                                let mut plain = c.clone();
                                plain.mirror_uv = false;
                                let layout = plain.box_uv_layout();
                                for (fi, f) in faces.iter().enumerate() {
                                    if let Some(img) = f {
                                        atlas.blit(img, layout[fi]);
                                    }
                                }
                            } else {
                                painted_slots.insert(slot);
                                for (fi, f) in faces.iter().enumerate() {
                                    if let Some(img) = f {
                                        atlas.blit(img, layout[fi]);
                                    }
                                }
                            }
                        }
                    }
                }
                Pending::Faces { element, faces } => {
                    if let Element::Cube(c) = &mut b.project.elements[*element] {
                        for (fi, f) in faces.iter().enumerate() {
                            let face = &mut c.faces[fi];
                            match f {
                                Some(r) => {
                                    let (x, y) = pos[image_base + r.img];
                                    let (u1, v1) = ((x + r.sub[0]) as f64, (y + r.sub[1]) as f64);
                                    let (u2, v2) = (u1 + r.sub[2] as f64, v1 + r.sub[3] as f64);
                                    face.uv = if r.flip {
                                        [u2, v1, u1, v2]
                                    } else {
                                        [u1, v1, u2, v2]
                                    };
                                    face.texture = FaceTexture::Texture(tex_id);
                                }
                                None => face.texture = FaceTexture::Disabled,
                            }
                        }
                    }
                }
            }
        }
        let mut texture = texture;
        texture.source = Some(atlas.png_data_url());
        texture.width = Some(aw as u32);
        texture.height = Some(ah as u32);
        texture.uv_width = Some(aw as f64);
        texture.uv_height = Some(ah as f64);
        if format == "java_block" {
            texture.extra.insert(
                "folder".into(),
                json!(if kind == Kind::Block { "block" } else { "item" }),
            );
        }
        b.project.textures.push(texture);
        b.project.resolution.width = aw as f64;
        b.project.resolution.height = ah as f64;
        stats = std::mem::take(&mut b.stats);
    }
    stats.parts = parts.len();

    if format == "java_block" {
        for (i, e) in project.elements.iter().enumerate() {
            if let Element::Cube(c) = e {
                check_java_rotation(c, &format!("box {i} ({})", c.name))?;
                if c.from
                    .iter()
                    .chain(c.to.iter())
                    .any(|v| *v < -16.0 || *v > 32.0)
                {
                    return Err(format!(
                        "box {i} ({}): Java block/item models must stay inside -16..32 on every axis (a block is 0..16)",
                        c.name
                    ));
                }
            }
        }
        if root
            .get("animations")
            .is_some_and(|a| a.as_array().is_some_and(|a| !a.is_empty()))
        {
            return Err("Java block/item models cannot be animated in Minecraft; use \"edition\": \"bedrock\" (attachables/entities) or kind \"entity\"".into());
        }
    }

    // Display settings.
    let display = match root.get("display") {
        Some(Value::String(p)) => Some(
            display_preset(p)
                .ok_or_else(|| format!("unknown display preset \"{p}\" (block, item, handheld)"))?,
        ),
        Some(Value::Object(o)) => Some(Value::Object(o.clone())),
        _ => match kind {
            Kind::Block => display_preset("block"),
            Kind::Item => display_preset("handheld"),
            Kind::Entity => None,
        },
    };
    if let Some(d) = display
        && kind != Kind::Entity
    {
        project.extra.insert("display".into(), d);
    }

    if let Some(anims) = root.get("animations") {
        for (i, a) in anims
            .as_array()
            .ok_or("\"animations\" must be a list")?
            .iter()
            .enumerate()
        {
            let at = format!("animations[{i}]");
            let o = a
                .as_object()
                .ok_or_else(|| format!("{at}: expected an object"))?;
            let expanded = Value::Object(expand_preset(&project, o, &at)?);
            project
                .animations
                .push(build_animation(&project, &expanded, &model_id, &at)?);
        }
    }
    stats.animations = project.animations.len();
    stats.bounds = project.bounds();
    if kind == Kind::Entity
        && let Some((min, _)) = stats.bounds
        && min[1] < -0.01
    {
        stats.warnings.push(format!(
            "the entity goes below its feet (min y = {:.2}); entities stand on y = 0",
            min[1]
        ));
    }
    if palette.names.is_empty() {
        return Err("no colours: add a \"palette\" or give shapes hex colours".into());
    }
    project
        .extra
        .insert("blockrust_spec".into(), original.clone());
    let _ = num;
    Ok((project, palette, stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_sprite_extrudes() {
        let spec = json!({
            "name": "Test Sword", "kind": "item",
            "palette": {"blade": "#9adfff", "hilt": "#6b4a2b", "dark": "#1c2a3a"},
            "colors": {"#": "dark", "b": "blade", "h": "hilt"},
            "parts": [{"name": "sword", "shapes": [{"type": "sprite", "art": [
                "....#",
                "...#b#",
                "..#b#",
                ".hh#",
                "h#h"
            ]}]}]
        });
        let (p, _, stats) = build(&spec).unwrap();
        assert_eq!(p.meta.model_format, "java_block");
        assert!(stats.cubes >= 5);
        assert!(p.extra.contains_key("display"));
        let text = bb_formats::java_block::compile(&p);
        assert!(text.contains("\"display\""));
    }

    #[test]
    fn entity_box_uv_and_presets() {
        let spec = json!({
            "name": "Piggy", "kind": "entity",
            "palette": {"pink": "#f0a0a8", "ink": "#2b1a1e"},
            "parts": [
                {"name": "body", "pivot": [0, 10, 0], "shapes": [{"type": "box", "from": [-5, 6, -8], "to": [5, 14, 8], "color": "pink", "material": "skin"}]},
                {"name": "head", "parent": "body", "pivot": [0, 12, -8], "shapes": [{"type": "box", "from": [-4, 8, -16], "to": [4, 16, -8], "color": "pink",
                    "faces": {"north": {"art": ["#....#", "......", ".##..."], "colors": {"#": "ink"}}}}]},
                {"name": "leg_left", "parent": "body", "pivot": [3, 6, -5], "mirror_x": true, "shapes": [{"type": "box", "from": [1, 0, -7], "to": [5, 6, -3], "color": "pink"}]},
                {"name": "leg_back_left", "parent": "body", "pivot": [3, 6, 5], "mirror_x": true, "shapes": [{"type": "box", "from": [1, 0, 3], "to": [5, 6, 7], "color": "pink"}]}
            ],
            "animations": [
                {"name": "walk", "preset": "walk", "legs": ["leg_left", "leg_right", "leg_back_left", "leg_back_right"], "body": "body", "head": "head"},
                {"name": "idle", "preset": "idle", "body": "body", "head": "head"}
            ]
        });
        let (p, _, stats) = build(&spec).unwrap();
        assert_eq!(p.meta.model_format, "bedrock");
        assert!(stats.warnings.is_empty(), "{:?}", stats.warnings);
        let cubes: Vec<&Cube> = p.elements.iter().filter_map(|e| e.as_cube()).collect();
        assert!(cubes.iter().all(|c| c.box_uv));
        // The mirrored leg shares the original's UV.
        let mirrored = cubes.iter().find(|c| c.mirror_uv).unwrap();
        assert!(
            cubes
                .iter()
                .any(|c| !c.mirror_uv && c.uv_offset == mirrored.uv_offset)
        );
        assert_eq!(p.animations.len(), 2);
        assert_eq!(p.animations[0].loop_mode, "loop");
        let geo = bb_formats::bedrock::compile(&p);
        assert!(geo.contains("\"uv\""));
    }

    #[test]
    fn java_rules_are_checked() {
        let spec = json!({"kind": "block", "palette": {"s": "#888"}, "parts": [{"name": "b", "shapes": [
            {"type": "box", "from": [0, 0, 0], "to": [16, 16, 16], "color": "s", "material": "stone", "rotation": [10, 0, 0]}]}]});
        assert!(build(&spec).unwrap_err().contains("22.5"));
        let ok = json!({"kind": "block", "palette": {"s": "#888"}, "parts": [{"name": "b", "shapes": [
            {"type": "box", "from": [0, 0, 0], "to": [16, 16, 16], "color": "s", "material": "stone"}]}]});
        let (p, _, _) = build(&ok).unwrap();
        // All six faces are identical stone 16x16? Different noise per face, so 6 images, but the atlas stays small.
        assert!(p.resolution.width <= 64.0);
    }
}
