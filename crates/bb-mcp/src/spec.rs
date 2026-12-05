//! The declarative model spec: a small JSON language that describes a
//! low-poly model as parts (bones) made of shapes, colored from a palette,
//! with keyframe animations. `build` turns a spec into a Blockbench project.
//!
//! The full reference with examples lives in the Blockrust skill
//! (`skills/blockrust-lowpoly/references/spec.md`).

use bb_core::animation::{Animation, DataPoint, Interpolation, Keyframe};
use bb_core::{Cube, Element, FaceDirection, FaceTexture, Group, Mesh, MeshFace, Project, Texture};
use serde_json::{Map, Value, json};

use crate::palette::{Palette, Variant};

type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shading {
    /// One color per shape.
    Flat,
    /// Top faces lighter, bottom faces darker (hue-shifted).
    Gradient,
    /// Faces pick base/light/dark/accent pseudo-randomly: gems, rocks, foliage.
    Facets,
}

impl Shading {
    fn parse(v: Option<&Value>, default: Shading, at: &str) -> Res<Shading> {
        match v.and_then(Value::as_str) {
            None => Ok(default),
            Some("flat") => Ok(Shading::Flat),
            Some("gradient") => Ok(Shading::Gradient),
            Some("facets") | Some("faceted") => Ok(Shading::Facets),
            Some(other) => Err(format!(
                "{at}: unknown shading \"{other}\" (use flat, gradient or facets)"
            )),
        }
    }
}

/// Summary of a built model, returned to the agent.
#[derive(Debug, Default)]
pub struct Stats {
    pub parts: usize,
    pub cubes: usize,
    pub meshes: usize,
    pub triangles: usize,
    pub animations: usize,
    pub bounds: Option<([f32; 3], [f32; 3])>,
    pub warnings: Vec<String>,
}

impl Stats {
    pub fn to_json(&self, project: &Project, palette: &Palette) -> Value {
        let size = self.bounds.map(|(a, b)| {
            [b[0] - a[0], b[1] - a[1], b[2] - a[2]].map(|v| (v * 100.0).round() / 100.0)
        });
        json!({
            "name": project.name,
            "format": project.meta.model_format,
            "parts": self.parts,
            "cubes": self.cubes,
            "meshes": self.meshes,
            "triangles": self.triangles,
            "animations": project.animations.iter().map(|a| json!({"name": a.name, "length": a.length, "loop": a.loop_mode})).collect::<Vec<_>>(),
            "bounds": self.bounds.map(|(a, b)| json!({"min": a, "max": b})),
            "size": size,
            "palette": palette.names.iter().zip(&palette.colors).map(|(n, c)| (n.clone(), json!(crate::palette::hex(*c)))).collect::<Map<String, Value>>(),
            "warnings": self.warnings,
        })
    }
}

pub(crate) fn num(v: &Value, at: &str) -> Res<f64> {
    v.as_f64()
        .ok_or_else(|| format!("{at}: expected a number, got {v}"))
}

pub(crate) fn vec3(v: Option<&Value>, at: &str) -> Res<Option<[f64; 3]>> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            let f = n.as_f64().unwrap_or(0.0);
            Ok(Some([f, f, f]))
        }
        Some(Value::Array(a)) if a.len() == 3 => {
            Ok(Some([num(&a[0], at)?, num(&a[1], at)?, num(&a[2], at)?]))
        }
        Some(other) => Err(format!("{at}: expected [x, y, z], got {other}")),
    }
}

pub(crate) fn req3(o: &Map<String, Value>, key: &str, at: &str) -> Res<[f64; 3]> {
    vec3(o.get(key), &format!("{at}.{key}"))?.ok_or_else(|| format!("{at}: missing \"{key}\""))
}

pub(crate) fn opt_num(o: &Map<String, Value>, key: &str, default: f64, at: &str) -> Res<f64> {
    match o.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => num(v, &format!("{at}.{key}")),
    }
}

/// Deterministic pseudo-random numbers in 0..1 for facet shading.
fn hash01(seed: u64, i: u64) -> f64 {
    let mut x = seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

fn pick_variant(shading: Shading, normal_y: f64, seed: u64, i: u64) -> Variant {
    match shading {
        Shading::Flat => Variant::Base,
        Shading::Gradient => {
            if normal_y > 0.55 {
                Variant::Light
            } else if normal_y < -0.55 {
                Variant::Dark
            } else {
                Variant::Base
            }
        }
        Shading::Facets => {
            let r = hash01(seed, i);
            // Mostly lit from above, with some variety.
            let bias = normal_y * 0.25;
            if r + bias > 0.78 {
                Variant::Light
            } else if r + bias < 0.18 {
                Variant::Dark
            } else if r > 0.62 {
                Variant::Accent
            } else {
                Variant::Base
            }
        }
    }
}

/// Mirror a part or bone name across X (`leg_left` → `leg_right`).
pub fn mirror_name(name: &str) -> String {
    for (a, b) in [
        ("left", "right"),
        ("right", "left"),
        ("Left", "Right"),
        ("Right", "Left"),
    ] {
        if name.contains(a) {
            return name.replacen(a, b, 1);
        }
    }
    for (a, b) in [("_l", "_r"), ("_r", "_l"), ("_L", "_R"), ("_R", "_L")] {
        if let Some(base) = name.strip_suffix(a) {
            return format!("{base}{b}");
        }
    }
    format!("{name}_mirror")
}

struct Ctx<'a> {
    project: &'a mut Project,
    palette: &'a mut Palette,
    texture: bb_core::Uuid,
    shading: Shading,
    seed: u64,
    stats: Stats,
    shape_counter: u64,
}

impl Ctx<'_> {
    fn color(&mut self, shape: &Map<String, Value>, at: &str) -> Res<usize> {
        let c = shape
            .get("color")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{at}: missing \"color\" (a palette name or #hex)"))?;
        self.palette.resolve(c).map_err(|e| format!("{at}: {e}"))
    }

    fn next_seed(&mut self, shape: &Map<String, Value>) -> u64 {
        self.shape_counter += 1;
        shape
            .get("seed")
            .and_then(Value::as_u64)
            .unwrap_or(self.seed.wrapping_add(self.shape_counter * 7919))
    }
}

/// Mirrors a shape description across X.
pub(crate) fn mirror_shape(shape: &Map<String, Value>) -> Map<String, Value> {
    let mut m = shape.clone();
    m.remove("mirror_x");
    m.insert("_mirrored".into(), json!(true));
    let neg_x = |v: &Value| -> Value {
        match v {
            Value::Array(a) if a.len() == 3 => {
                json!([-a[0].as_f64().unwrap_or(0.0), a[1], a[2]])
            }
            other => other.clone(),
        }
    };
    if let (Some(Value::Array(from)), Some(Value::Array(to))) = (shape.get("from"), shape.get("to"))
        && from.len() == 3
        && to.len() == 3
    {
        let fx = from[0].as_f64().unwrap_or(0.0);
        let tx = to[0].as_f64().unwrap_or(0.0);
        m.insert("from".into(), json!([-tx, from[1], from[2]]));
        m.insert("to".into(), json!([-fx, to[1], to[2]]));
    }
    for key in ["center", "base", "origin", "position"] {
        if let Some(v) = shape.get(key) {
            m.insert(key.into(), neg_x(v));
        }
    }
    if let Some(Value::Array(r)) = shape.get("rotation")
        && r.len() == 3
    {
        m.insert(
            "rotation".into(),
            json!([
                r[0],
                -r[1].as_f64().unwrap_or(0.0),
                -r[2].as_f64().unwrap_or(0.0)
            ]),
        );
    }
    if let Some(Value::Array(verts)) = shape.get("vertices") {
        m.insert(
            "vertices".into(),
            Value::Array(verts.iter().map(neg_x).collect()),
        );
        if let Some(Value::Array(faces)) = shape.get("faces") {
            let flipped: Vec<Value> = faces
                .iter()
                .map(|f| match f {
                    Value::Array(idx) => Value::Array(idx.iter().rev().cloned().collect()),
                    other => other.clone(),
                })
                .collect();
            m.insert("faces".into(), Value::Array(flipped));
        }
    }
    if let Some(Value::Object(faces)) = shape.get("faces") {
        // Per-face colors of boxes: east and west swap.
        let mut f = faces.clone();
        let east = faces.get("east").cloned();
        let west = faces.get("west").cloned();
        f.remove("east");
        f.remove("west");
        if let Some(w) = west {
            f.insert("east".into(), w);
        }
        if let Some(e) = east {
            f.insert("west".into(), e);
        }
        m.insert("faces".into(), Value::Object(f));
    }
    m
}

fn finish_mesh(
    ctx: &mut Ctx,
    mut mesh: Mesh,
    shape: &Map<String, Value>,
    color: usize,
    shading: Shading,
    seed: u64,
    at: &str,
) -> Res<Mesh> {
    if let Some(taper) = shape.get("taper") {
        // Scale X/Z of vertices by height: 1 at the bottom, `taper` at the top.
        let t = num(taper, &format!("{at}.taper"))?;
        let ys: Vec<f64> = mesh.vertices.iter().map(|(_, p)| p[1]).collect();
        let (lo, hi) = ys
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
        if hi > lo {
            for (_, p) in mesh.vertices.iter_mut() {
                let k = 1.0 + (t - 1.0) * (p[1] - lo) / (hi - lo);
                p[0] *= k;
                p[2] *= k;
            }
        }
    }
    let jitter = opt_num(shape, "jitter", 0.0, at)?;
    if jitter > 0.0 {
        mesh.jitter(jitter, seed);
    }
    mesh.rotation = vec3(shape.get("rotation"), &format!("{at}.rotation"))?.unwrap_or([0.0; 3]);
    let rot = bb_core::transform::rotation_quat(mesh.rotation).as_dquat();
    let keys: Vec<String> = mesh.faces.iter().map(|(k, _)| k.clone()).collect();
    for (i, key) in keys.iter().enumerate() {
        let Some(face) = mesh.face(key).cloned() else {
            continue;
        };
        let n = rot * mesh.normal(&face);
        let variant = pick_variant(shading, n.y, seed, i as u64);
        let r = ctx.palette.uv_rect(color, variant);
        let corners = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]];
        let mut face = face;
        face.uv = face
            .vertices
            .iter()
            .enumerate()
            .map(|(j, k)| (k.clone(), corners[j % 4]))
            .collect();
        face.texture = FaceTexture::Texture(ctx.texture);
        if let Some(f) = bb_core::mesh::keyed_get_mut(&mut mesh.faces, key) {
            *f = face;
        }
    }
    mesh.shading = "flat".into();
    ctx.stats.meshes += 1;
    ctx.stats.triangles += mesh
        .faces
        .iter()
        .map(|(_, f)| f.vertices.len().saturating_sub(2))
        .sum::<usize>();
    Ok(mesh)
}

/// A box as a mesh (for taper / jitter), centered on X/Z, from y=0.
fn box_mesh(size: [f64; 3]) -> Mesh {
    let mut m = Mesh::cube(1.0, 1.0);
    m.scale(size);
    m
}

fn build_shape(
    ctx: &mut Ctx,
    shape: &Map<String, Value>,
    part_shading: Shading,
    at: &str,
) -> Res<Vec<Element>> {
    let kind = shape
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("box")
        .to_ascii_lowercase();
    let shading = Shading::parse(shape.get("shading"), part_shading, at)?;
    let color = ctx.color(shape, at)?;
    let seed = ctx.next_seed(shape);
    let name = shape
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&kind)
        .to_owned();
    let element = match kind.as_str() {
        "box" | "cube" => {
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
                        [c[0] - s[0] / 2.0, c[1] - s[1] / 2.0, c[2] - s[2] / 2.0],
                        [c[0] + s[0] / 2.0, c[1] + s[1] / 2.0, c[2] + s[2] / 2.0],
                    )
                }
            };
            let (from, to) = (
                [0, 1, 2].map(|i| from[i].min(to[i])),
                [0, 1, 2].map(|i| from[i].max(to[i])),
            );
            let center = [0, 1, 2].map(|i| (from[i] + to[i]) / 2.0);
            if shape.contains_key("taper") || shape.contains_key("jitter") {
                let size = [0, 1, 2].map(|i| to[i] - from[i]);
                let mut mesh = box_mesh(size);
                mesh.name = name;
                mesh.origin = [center[0], from[1], center[2]];
                let mesh = finish_mesh(ctx, mesh, shape, color, shading, seed, at)?;
                Element::Mesh(mesh)
            } else {
                let rotation =
                    vec3(shape.get("rotation"), &format!("{at}.rotation"))?.unwrap_or([0.0; 3]);
                let origin = vec3(shape.get("origin"), &format!("{at}.origin"))?.unwrap_or(center);
                let face_colors = shape.get("faces").and_then(Value::as_object);
                let mut cube = Cube {
                    name,
                    from,
                    to,
                    origin,
                    rotation,
                    inflate: opt_num(shape, "inflate", 0.0, at)?,
                    box_uv: false,
                    ..Default::default()
                };
                for (i, dir) in FaceDirection::ALL.into_iter().enumerate() {
                    let face_color = match face_colors.and_then(|f| f.get(dir.key())) {
                        Some(Value::String(c)) => ctx
                            .palette
                            .resolve(c)
                            .map_err(|e| format!("{at}.faces.{}: {e}", dir.key()))?,
                        Some(Value::Null) => {
                            cube.face_mut(dir).texture = FaceTexture::Disabled;
                            continue;
                        }
                        _ => color,
                    };
                    let ny = f64::from(dir.normal()[1]);
                    let variant = pick_variant(shading, ny, seed, i as u64);
                    let face = cube.face_mut(dir);
                    face.uv = ctx.palette.uv_rect(face_color, variant);
                    face.texture = FaceTexture::Texture(ctx.texture);
                }
                ctx.stats.cubes += 1;
                ctx.stats.triangles += 12;
                Element::Cube(cube)
            }
        }
        "sphere" | "ball" | "ellipsoid" => {
            let center = req3(shape, "center", at)?;
            let subdivisions = opt_num(shape, "subdivisions", 1.0, at)?.clamp(0.0, 3.0) as u32;
            let (radius, scale) = match vec3(shape.get("size"), &format!("{at}.size"))? {
                Some(s) => (0.5, s),
                None => {
                    let r = opt_num(shape, "radius", 0.0, at)?;
                    if r <= 0.0 {
                        return Err(format!("{at}: a sphere needs \"radius\" or \"size\""));
                    }
                    (r, [1.0; 3])
                }
            };
            let mut mesh = Mesh::icosphere(radius, subdivisions, 1.0);
            for (_, p) in mesh.vertices.iter_mut() {
                p[1] -= radius;
            }
            mesh.scale(scale);
            mesh.name = name;
            mesh.origin = center;
            Element::Mesh(finish_mesh(ctx, mesh, shape, color, shading, seed, at)?)
        }
        "cylinder" | "cone" | "pyramid" | "prism" => {
            let base = vec3(shape.get("base"), &format!("{at}.base"))?
                .or(vec3(shape.get("center"), &format!("{at}.center"))?)
                .ok_or_else(|| format!("{at}: missing \"base\" (center of the bottom face)"))?;
            let radius = opt_num(shape, "radius", 0.0, at)?;
            let height = opt_num(shape, "height", 0.0, at)?;
            if radius <= 0.0 || height == 0.0 {
                return Err(format!(
                    "{at}: needs a positive \"radius\" and a \"height\""
                ));
            }
            let default_sides = match kind.as_str() {
                "pyramid" => 4.0,
                "prism" => 3.0,
                _ => 8.0,
            };
            let sides = opt_num(shape, "sides", default_sides, at)?.clamp(3.0, 64.0) as usize;
            let mut mesh = if kind == "cone" || kind == "pyramid" {
                Mesh::cone(radius, height.abs(), sides, 1.0)
            } else {
                Mesh::cylinder(radius, height.abs(), sides, 1.0)
            };
            if height < 0.0 {
                // Hanging down: flip upside down (and keep faces outward).
                mesh.scale([1.0, -1.0, 1.0]);
                for (_, f) in mesh.faces.iter_mut() {
                    f.vertices.reverse();
                }
            }
            let scale = vec3(shape.get("scale"), &format!("{at}.scale"))?;
            if let Some(s) = scale {
                mesh.scale(s);
            }
            mesh.name = name;
            mesh.origin = base;
            Element::Mesh(finish_mesh(ctx, mesh, shape, color, shading, seed, at)?)
        }
        "plane" => {
            let center = req3(shape, "center", at)?;
            let size = match shape.get("size") {
                Some(Value::Array(a)) if a.len() == 2 => [num(&a[0], at)?, 1.0, num(&a[1], at)?],
                Some(v) => {
                    let s = num(v, &format!("{at}.size"))?;
                    [s, 1.0, s]
                }
                None => return Err(format!("{at}: a plane needs \"size\" ([width, depth])")),
            };
            let mut mesh = Mesh::plane(1.0, 1.0);
            mesh.scale(size);
            mesh.name = name;
            mesh.origin = center;
            Element::Mesh(finish_mesh(ctx, mesh, shape, color, shading, seed, at)?)
        }
        "mesh" | "poly" | "polyhedron" => {
            let origin = vec3(shape.get("origin"), &format!("{at}.origin"))?
                .or(vec3(shape.get("center"), &format!("{at}.center"))?)
                .unwrap_or([0.0; 3]);
            let verts = shape
                .get("vertices")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("{at}: a mesh needs \"vertices\": [[x,y,z], ...]"))?;
            let faces = shape
                .get("faces")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    format!("{at}: a mesh needs \"faces\": [[0,1,2], [0,2,3,4], ...]")
                })?;
            let mut mesh = Mesh::default();
            let mut keys = Vec::with_capacity(verts.len());
            for (i, v) in verts.iter().enumerate() {
                let p = vec3(Some(v), &format!("{at}.vertices[{i}]"))?.unwrap_or_default();
                keys.push(mesh.add_vertex(p));
            }
            for (fi, f) in faces.iter().enumerate() {
                let idx = f.as_array().ok_or_else(|| {
                    format!("{at}.faces[{fi}]: expected a list of vertex indices")
                })?;
                if !(3..=4).contains(&idx.len()) {
                    return Err(format!(
                        "{at}.faces[{fi}]: faces have 3 or 4 vertices (split bigger polygons)"
                    ));
                }
                let mut vk = Vec::new();
                for i in idx {
                    let i = i.as_u64().unwrap_or(u64::MAX) as usize;
                    let k = keys.get(i).ok_or_else(|| {
                        format!("{at}.faces[{fi}]: vertex index {i} out of range")
                    })?;
                    vk.push(k.clone());
                }
                mesh.add_face(MeshFace::new(vk));
            }
            mesh.name = name;
            mesh.origin = origin;
            Element::Mesh(finish_mesh(ctx, mesh, shape, color, shading, seed, at)?)
        }
        other => {
            return Err(format!(
                "{at}: unknown shape type \"{other}\" (box, sphere, cylinder, cone, pyramid, prism, plane, mesh)"
            ));
        }
    };
    let mut out = vec![element];
    if shape.get("mirror_x").and_then(Value::as_bool) == Some(true) {
        let mirrored = mirror_shape(shape);
        out.extend(build_shape(
            ctx,
            &mirrored,
            part_shading,
            &format!("{at} (mirrored)"),
        )?);
    }
    Ok(out)
}

/// Expands `mirror_x` parts into mirrored copies of themselves and their
/// descendants.
pub(crate) fn expand_parts(parts: &[Value]) -> Res<Vec<Map<String, Value>>> {
    let mut list: Vec<Map<String, Value>> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        let o = p
            .as_object()
            .ok_or_else(|| format!("parts[{i}]: expected an object"))?;
        if o.get("name")
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            return Err(format!("parts[{i}]: missing \"name\""));
        }
        list.push(o.clone());
    }
    let name_of = |o: &Map<String, Value>| {
        o.get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let parent_of =
        |o: &Map<String, Value>| o.get("parent").and_then(Value::as_str).map(str::to_owned);
    let mut extra = Vec::new();
    for root in list
        .iter()
        .filter(|o| o.get("mirror_x").and_then(Value::as_bool) == Some(true))
    {
        // The root and every part below it.
        let mut family = vec![name_of(root)];
        let mut grew = true;
        while grew {
            grew = false;
            for o in &list {
                let n = name_of(o);
                if !family.contains(&n) && parent_of(o).is_some_and(|p| family.contains(&p)) {
                    family.push(n);
                    grew = true;
                }
            }
        }
        for o in list.iter().filter(|o| family.contains(&name_of(o))) {
            let mut m = o.clone();
            m.remove("mirror_x");
            m.insert("name".into(), json!(mirror_name(&name_of(o))));
            if let Some(p) = parent_of(o)
                && family.contains(&p)
            {
                m.insert("parent".into(), json!(mirror_name(&p)));
            }
            for key in ["pivot", "origin"] {
                if let Some(Value::Array(a)) = o.get(key)
                    && a.len() == 3
                {
                    m.insert(
                        key.into(),
                        json!([-a[0].as_f64().unwrap_or(0.0), a[1], a[2]]),
                    );
                }
            }
            if let Some(Value::Array(r)) = o.get("rotation")
                && r.len() == 3
            {
                m.insert(
                    "rotation".into(),
                    json!([
                        r[0],
                        -r[1].as_f64().unwrap_or(0.0),
                        -r[2].as_f64().unwrap_or(0.0)
                    ]),
                );
            }
            if let Some(Value::Array(shapes)) = o.get("shapes") {
                m.insert(
                    "shapes".into(),
                    Value::Array(
                        shapes
                            .iter()
                            .map(|s| {
                                s.as_object()
                                    .map_or(s.clone(), |s| Value::Object(mirror_shape(s)))
                            })
                            .collect(),
                    ),
                );
            }
            extra.push(m);
        }
    }
    for o in &mut list {
        o.remove("mirror_x");
    }
    list.extend(extra);
    Ok(list)
}

fn keyframe_value(v: &Value, at: &str) -> Res<DataPoint> {
    match v {
        Value::Array(a) if a.len() == 3 => {
            let mut values: [String; 3] = Default::default();
            for i in 0..3 {
                values[i] = match &a[i] {
                    Value::Number(n) => {
                        bb_core::animation::format_number(n.as_f64().unwrap_or(0.0))
                    }
                    Value::String(s) => s.clone(),
                    other => {
                        return Err(format!(
                            "{at}: expected a number or Molang string, got {other}"
                        ));
                    }
                };
            }
            Ok(DataPoint {
                values,
                numeric: [false; 3],
                extra: Default::default(),
            })
        }
        Value::Number(n) => {
            let s = bb_core::animation::format_number(n.as_f64().unwrap_or(0.0));
            Ok(DataPoint {
                values: [s.clone(), s.clone(), s],
                numeric: [false; 3],
                extra: Default::default(),
            })
        }
        other => Err(format!("{at}: expected [x, y, z], got {other}")),
    }
}

fn parse_interpolation(v: Option<&Value>, default: Interpolation) -> Interpolation {
    match v.and_then(Value::as_str) {
        Some("smooth") | Some("catmullrom") => Interpolation::CatmullRom,
        Some("linear") => Interpolation::Linear,
        Some("step") => Interpolation::Step,
        Some("bezier") | Some("ease") => Interpolation::Bezier,
        _ => default,
    }
}

pub(crate) fn build_animation(
    project: &Project,
    a: &Value,
    model_id: &str,
    at: &str,
) -> Res<Animation> {
    let o = a
        .as_object()
        .ok_or_else(|| format!("{at}: expected an object"))?;
    let raw_name = o
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{at}: missing \"name\""))?;
    let name = if raw_name.starts_with("animation.") {
        raw_name.to_owned()
    } else {
        format!("animation.{model_id}.{raw_name}")
    };
    let loop_mode = match o.get("loop") {
        Some(Value::Bool(true)) => "loop",
        Some(Value::String(s)) if s == "loop" => "loop",
        Some(Value::String(s)) if s == "hold" => "hold",
        Some(Value::Bool(false)) | Some(Value::String(_)) => "once",
        _ => "loop",
    };
    let default_interp = parse_interpolation(o.get("interpolation"), Interpolation::CatmullRom);
    let mut anim = Animation {
        name,
        loop_mode: loop_mode.into(),
        length: opt_num(o, "length", 0.0, at)?,
        snapping: opt_num(o, "fps", 24.0, at)?,
        ..Default::default()
    };
    let bones = o.get("bones").and_then(Value::as_object).ok_or_else(|| {
        format!("{at}: missing \"bones\": {{\"part_name\": {{\"rotation\": {{\"0\": [x,y,z]}}}}}}")
    })?;
    for (bone, channels) in bones {
        let group = project
            .groups
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case(bone))
            .ok_or_else(|| {
                format!(
                    "{at}.bones: no part named \"{bone}\" (parts: {})",
                    project
                        .groups
                        .iter()
                        .map(|g| g.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        let (gid, gname) = (group.uuid, group.name.clone());
        let channels = channels
            .as_object()
            .ok_or_else(|| format!("{at}.bones.{bone}: expected {{\"rotation\": ..., \"position\": ..., \"scale\": ...}}"))?;
        for (channel, frames) in channels {
            if !matches!(channel.as_str(), "rotation" | "position" | "scale") {
                return Err(format!(
                    "{at}.bones.{bone}: unknown channel \"{channel}\" (rotation, position, scale)"
                ));
            }
            let cat = format!("{at}.bones.{bone}.{channel}");
            let mut keyframes = Vec::new();
            match frames {
                Value::Object(map) => {
                    for (time, v) in map {
                        let t: f64 = time
                            .trim()
                            .parse()
                            .map_err(|_| format!("{cat}: \"{time}\" is not a time in seconds"))?;
                        let (value, interp) = match v {
                            Value::Object(k) => (
                                k.get("value")
                                    .or(k.get("post"))
                                    .ok_or_else(|| format!("{cat}.{time}: missing \"value\""))?,
                                parse_interpolation(k.get("interpolation"), default_interp),
                            ),
                            other => (other, default_interp),
                        };
                        let mut kf = Keyframe::new(channel, t, [0.0; 3]);
                        kf.data_points = vec![keyframe_value(value, &format!("{cat}.{time}"))?];
                        kf.interpolation = interp;
                        keyframes.push(kf);
                    }
                }
                Value::String(expr) => {
                    // One Molang expression for the X axis (e.g. a sine wave).
                    let mut kf = Keyframe::new(channel, 0.0, [0.0; 3]);
                    let zero = if channel == "scale" { "1" } else { "0" };
                    kf.data_points[0].values = [expr.clone(), zero.into(), zero.into()];
                    keyframes.push(kf);
                }
                other => {
                    let mut kf = Keyframe::new(channel, 0.0, [0.0; 3]);
                    kf.data_points = vec![keyframe_value(other, &cat)?];
                    keyframes.push(kf);
                }
            }
            anim.animator_mut(gid, &gname).keyframes.extend(keyframes);
        }
    }
    if anim.length <= 0.0 {
        anim.length = anim.max_keyframe_time().max(1.0);
    }
    Ok(anim)
}

/// Builds a project from a spec. Returns the project, its palette and stats.
/// Specs with `"style": "minecraft"` (or a `kind`) use the Minecraft builder.
pub fn build(spec: &Value) -> Res<(Project, Palette, Stats)> {
    if spec.get("style").and_then(Value::as_str) == Some("minecraft")
        || spec.get("kind").is_some()
        || spec.get("template").is_some()
    {
        return crate::minecraft::build(spec);
    }
    let root = spec
        .as_object()
        .ok_or("the spec must be a JSON object with \"name\", \"palette\" and \"parts\"")?;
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
    let parts = root
        .get("parts")
        .and_then(Value::as_array)
        .ok_or("the spec needs \"parts\": [{\"name\": ..., \"shapes\": [...]}]")?;
    let parts = expand_parts(parts)?;
    let has_mesh = parts.iter().any(|p| {
        p.get("shapes").and_then(Value::as_array).is_some_and(|s| {
            s.iter().any(|s| {
                let t = s.get("type").and_then(Value::as_str).unwrap_or("box");
                !matches!(t, "box" | "cube")
                    || s.get("taper").is_some()
                    || s.get("jitter").is_some()
            })
        })
    });
    let format = match root.get("format").and_then(Value::as_str) {
        Some("bedrock") if has_mesh => {
            return Err("format \"bedrock\" only supports boxes without taper/jitter; use \"free\" (or leave format out)".into());
        }
        Some("bedrock") => "bedrock",
        Some("free") | Some("generic") => "free",
        Some("auto") | None => {
            if has_mesh {
                "free"
            } else {
                "bedrock"
            }
        }
        Some(other) => return Err(format!("unknown format \"{other}\" (auto, free, bedrock)")),
    };

    let mut project = Project::new(format);
    project.name = name.clone();
    project.meta.box_uv = false;
    project
        .extra
        .insert("model_identifier".into(), json!(model_id));
    let mut palette = Palette::default();
    if let Some(p) = root.get("palette") {
        let map = p
            .as_object()
            .ok_or("\"palette\" must be an object like {\"fur\": \"#e07a3a\"}")?;
        for (n, c) in map {
            let text = c
                .as_str()
                .ok_or_else(|| format!("palette.{n}: expected a color string"))?;
            let rgb = crate::palette::parse_color(text)
                .ok_or_else(|| format!("palette.{n}: \"{text}\" is not a color (use #rrggbb)"))?;
            palette.set(n, rgb);
        }
    }
    let texture = Texture {
        name: "palette.png".into(),
        ..Default::default()
    };
    let texture_id = texture.uuid;
    let shading = Shading::parse(root.get("shading"), Shading::Gradient, "spec")?;
    let mut ctx = Ctx {
        project: &mut project,
        palette: &mut palette,
        texture: texture_id,
        shading,
        seed: root.get("seed").and_then(Value::as_u64).unwrap_or(1),
        stats: Stats::default(),
        shape_counter: 0,
    };

    // Groups first, so parents can be referenced in any order.
    let mut ids = std::collections::HashMap::new();
    for (i, part) in parts.iter().enumerate() {
        let at = format!("parts[{i}] ({})", part["name"].as_str().unwrap_or(""));
        let pname = part["name"].as_str().unwrap_or("part").to_owned();
        if ids.contains_key(&pname) {
            return Err(format!("{at}: duplicate part name \"{pname}\""));
        }
        let group = Group {
            name: pname.clone(),
            origin: vec3(
                part.get("pivot").or(part.get("origin")),
                &format!("{at}.pivot"),
            )?
            .unwrap_or([0.0; 3]),
            rotation: vec3(part.get("rotation"), &format!("{at}.rotation"))?.unwrap_or([0.0; 3]),
            color: (i % 8) as i64,
            ..Default::default()
        };
        let id = ctx.project.add_group(group, None);
        ids.insert(pname, id);
    }
    for (i, part) in parts.iter().enumerate() {
        let pname = part["name"].as_str().unwrap_or("part");
        if let Some(parent) = part.get("parent").and_then(Value::as_str) {
            let pid = *ids.get(parent).ok_or_else(|| {
                format!("parts[{i}] ({pname}): parent \"{parent}\" is not a part name")
            })?;
            let id = ids[pname];
            // Refuse cycles.
            let mut cur = Some(pid);
            while let Some(c) = cur {
                if c == id {
                    return Err(format!(
                        "parts[{i}] ({pname}): parent chain loops back to itself"
                    ));
                }
                cur = ctx.project.parent_of(c);
            }
            ctx.project.move_node(id, Some(pid), None);
        }
    }
    for (i, part) in parts.iter().enumerate() {
        let pname = part["name"].as_str().unwrap_or("part");
        let at = format!("parts[{i}] ({pname})");
        let part_shading = Shading::parse(part.get("shading"), ctx.shading, &at)?;
        let gid = ids[pname];
        let shapes = part
            .get("shapes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if shapes.is_empty() && part.get("parent").is_none() && parts.len() == 1 {
            ctx.stats.warnings.push(format!("{at}: has no shapes"));
        }
        for (si, s) in shapes.iter().enumerate() {
            let sat = format!("{at}.shapes[{si}]");
            let so = s
                .as_object()
                .ok_or_else(|| format!("{sat}: expected an object"))?;
            for e in build_shape(&mut ctx, so, part_shading, &sat)? {
                ctx.project.add_element(e, Some(gid));
            }
        }
    }
    let mut stats = std::mem::take(&mut ctx.stats);
    stats.parts = parts.len();
    if palette.names.is_empty() {
        return Err("no colors: add a \"palette\" or give shapes hex colors".into());
    }
    if palette.names.len() > 32 {
        stats.warnings.push(format!(
            "{} colors: low-poly models look best with 4–12",
            palette.names.len()
        ));
    }
    let (w, h) = (palette.width(), palette.height());
    let mut texture = texture;
    texture.source = Some(palette.data_url());
    texture.width = Some(w);
    texture.height = Some(h);
    texture.uv_width = Some(w as f64);
    texture.uv_height = Some(h as f64);
    project.textures.push(texture);
    project.resolution.width = w as f64;
    project.resolution.height = h as f64;

    if let Some(anims) = root.get("animations") {
        let list = anims.as_array().ok_or("\"animations\" must be a list")?;
        for (i, a) in list.iter().enumerate() {
            let anim = build_animation(&project, a, &model_id, &format!("animations[{i}]"))?;
            project.animations.push(anim);
        }
    }
    stats.animations = project.animations.len();
    stats.bounds = project.bounds();
    if let Some((min, _)) = stats.bounds
        && min[1] < -0.01
    {
        stats.warnings.push(format!(
            "the model goes below the ground (min y = {:.2}); models usually stand on y = 0",
            min[1]
        ));
    }
    project.extra.insert("blockrust_spec".into(), spec.clone());
    Ok((project, palette, stats))
}

/// Applies an edit to a spec: replaces/adds parts and animations by name,
/// removes them, merges palette colors and sets top-level fields.
pub fn edit(spec: &mut Value, edit: &Map<String, Value>) -> Res<Vec<String>> {
    let mut log = Vec::new();
    let root = spec
        .as_object_mut()
        .ok_or("the current spec is not an object")?;
    for key in [
        "name",
        "format",
        "shading",
        "seed",
        "style",
        "kind",
        "edition",
        "display",
        "texture_size",
        "template",
        "build",
        "face",
        "material",
        "markings",
        "belly",
        "remove",
        "extra_animations",
        "colors",
        "texture_animation",
    ] {
        if let Some(v) = edit.get(key) {
            root.insert(key.into(), v.clone());
            log.push(format!("set {key}"));
        }
    }
    if let Some(p) = edit.get("palette").and_then(Value::as_object) {
        let pal = root
            .entry("palette")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("palette is not an object")?;
        for (k, v) in p {
            pal.insert(k.clone(), v.clone());
            log.push(format!("color {k} = {v}"));
        }
    }
    let upsert = |root: &mut Map<String, Value>,
                  key: &str,
                  items: &[Value],
                  log: &mut Vec<String>|
     -> Res<()> {
        let list = root
            .entry(key)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("{key} is not a list"))?;
        for item in items {
            let n = item
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("every item in {key} needs a \"name\""))?;
            match list
                .iter()
                .position(|x| x.get("name").and_then(Value::as_str) == Some(n))
            {
                Some(i) => {
                    list[i] = item.clone();
                    log.push(format!("replaced {key} \"{n}\""));
                }
                None => {
                    list.push(item.clone());
                    log.push(format!("added {key} \"{n}\""));
                }
            }
        }
        Ok(())
    };
    let remove =
        |root: &mut Map<String, Value>, key: &str, names: &[Value], log: &mut Vec<String>| {
            if let Some(list) = root.get_mut(key).and_then(Value::as_array_mut) {
                for n in names.iter().filter_map(Value::as_str) {
                    let before = list.len();
                    list.retain(|x| x.get("name").and_then(Value::as_str) != Some(n));
                    if list.len() < before {
                        log.push(format!("removed {key} \"{n}\""));
                    } else {
                        log.push(format!("no {key} named \"{n}\" to remove"));
                    }
                }
            }
        };
    if let Some(Value::Array(items)) = edit.get("upsert_parts").or(edit.get("parts")) {
        upsert(root, "parts", items, &mut log)?;
    }
    if let Some(Value::Array(names)) = edit.get("remove_parts") {
        remove(root, "parts", names, &mut log);
        // Their bones leave the animations too.
        if let Some(anims) = root.get_mut("animations").and_then(Value::as_array_mut) {
            for a in anims {
                if let Some(bones) = a.get_mut("bones").and_then(Value::as_object_mut) {
                    for n in names.iter().filter_map(Value::as_str) {
                        bones.remove(n);
                    }
                }
            }
        }
    }
    if let Some(Value::Array(items)) = edit.get("upsert_animations").or(edit.get("animations")) {
        upsert(root, "animations", items, &mut log)?;
    }
    if let Some(Value::Array(names)) = edit.get("remove_animations") {
        remove(root, "animations", names, &mut log);
    }
    if log.is_empty() {
        return Err("nothing to change: use palette, upsert_parts, remove_parts, upsert_animations, remove_animations, name, shading".into());
    }
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "name": "Test Critter",
            "palette": {"body": "#e07a3a", "dark": "#3b2a20"},
            "parts": [
                {"name": "body", "pivot": [0, 4, 0], "shapes": [
                    {"type": "box", "center": [0, 4, 0], "size": [6, 4, 8], "color": "body"},
                    {"type": "sphere", "center": [0, 9, -3], "radius": 2.5, "color": "body", "shading": "facets"}
                ]},
                {"name": "leg_left", "parent": "body", "pivot": [2, 2, 2], "mirror_x": true, "shapes": [
                    {"type": "cylinder", "base": [2, 0, 2], "radius": 0.8, "height": 2.5, "sides": 6, "color": "dark", "taper": 0.7}
                ]}
            ],
            "animations": [{"name": "walk", "length": 1, "bones": {
                "leg_left": {"rotation": {"0": [20, 0, 0], "0.5": [-20, 0, 0], "1": [20, 0, 0]}},
                "leg_right": {"rotation": {"0": [-20, 0, 0], "0.5": [20, 0, 0], "1": [-20, 0, 0]}},
                "body": {"position": "math.sin(q.anim_time * 720) * 0.3"}
            }}]
        })
    }

    #[test]
    fn builds_parts_mirrors_and_animations() {
        let (p, pal, stats) = build(&sample()).unwrap();
        assert_eq!(p.meta.model_format, "free");
        assert_eq!(p.groups.len(), 3);
        let right = p.groups.iter().find(|g| g.name == "leg_right").unwrap();
        assert_eq!(right.origin, [-2.0, 2.0, 2.0]);
        assert_eq!(stats.cubes, 1);
        assert_eq!(stats.meshes, 3);
        assert_eq!(pal.names, vec!["body", "dark"]);
        assert_eq!(p.animations[0].name, "animation.test_critter.walk");
        assert_eq!(p.animations[0].loop_mode, "loop");
        let (min, _) = stats.bounds.unwrap();
        assert!(min[1] >= -0.001, "stands on the ground: {min:?}");
        // The mirrored leg is parented to the body.
        assert_eq!(p.parent_of(right.uuid), Some(p.groups[0].uuid));
        // Saves and loads as a .bbmodel.
        let text = bb_formats::bbmodel::compile(&p, false);
        let back = bb_formats::bbmodel::parse(&text).unwrap();
        assert_eq!(back.elements.len(), p.elements.len());
        assert_eq!(back.textures.len(), 1);
    }

    #[test]
    fn helpful_errors() {
        let e = build(
            &json!({"parts": [{"name": "a", "shapes": [{"type": "sphere", "color": "#fff"}]}]}),
        )
        .unwrap_err();
        assert!(
            e.contains("parts[0] (a).shapes[0]") && e.contains("center"),
            "{e}"
        );
        let e = build(&json!({"palette": {"x": "#fff"}, "parts": [{"name": "a", "shapes": [{"type": "box", "center": [0,0,0], "size": [1,1,1], "color": "nope"}]}]})).unwrap_err();
        assert!(e.contains("unknown color"), "{e}");
        let e =
            build(&json!({"palette": {"x": "#fff"}, "parts": [{"name": "a", "parent": "zzz"}]}))
                .unwrap_err();
        assert!(e.contains("parent"), "{e}");
    }

    #[test]
    fn edits_merge_by_name() {
        let mut s = sample();
        let log = edit(
            &mut s,
            json!({"palette": {"body": "#ffffff"}, "remove_parts": ["leg_left"], "upsert_parts": [{"name": "tail", "parent": "body", "shapes": []}]})
                .as_object()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(log.len(), 3);
        assert_eq!(s["palette"]["body"], "#ffffff");
        assert!(
            s["parts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p["name"] == "tail")
        );
        assert_eq!(mirror_name("ear_l"), "ear_r");
        assert_eq!(mirror_name("leftWing"), "rightWing");
    }
}
