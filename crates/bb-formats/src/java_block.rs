//! Minecraft Java Edition block/item models (`.json`), ported from
//! Blockbench's `js/formats/java/java_block.ts`.

use std::path::{Path, PathBuf};

use bb_core::element::{Cube, Element, FaceDirection, FaceTexture};
use bb_core::project::Project;
use bb_core::{Texture, Uuid};
use serde_json::{Map, Value, json};

use crate::{Codec, FormatError, Result};

pub struct JavaBlockCodec;

impl Codec for JavaBlockCodec {
    fn id(&self) -> &'static str {
        "java_block"
    }
    fn extension(&self) -> &'static str {
        "json"
    }
    fn import(&self, bytes: &[u8]) -> Result<Project> {
        let text = std::str::from_utf8(bytes).map_err(|e| invalid(e.to_string()))?;
        parse(text, None)
    }
    fn export(&self, project: &Project) -> Result<Vec<u8>> {
        Ok(compile(project).into_bytes())
    }
}

fn invalid(reason: impl Into<String>) -> FormatError {
    FormatError::Invalid {
        format: "Java block model",
        reason: reason.into(),
    }
}

fn num(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!((v * 1e6).round() / 1e6)
    }
}

fn vec3(v: [f64; 3]) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}

/// `Texture.javaTextureLink`: `namespace:folder/name` without extension.
pub fn texture_link(t: &Texture) -> String {
    let name = t
        .name
        .rsplit_once('.')
        .map_or(t.name.as_str(), |(base, ext)| {
            if (2..=8).contains(&ext.len()) {
                base
            } else {
                t.name.as_str()
            }
        });
    let mut link = name.to_owned();
    if let Some(folder) = t
        .extra
        .get("folder")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        link = format!("{folder}/{link}");
    }
    if let Some(ns) = t
        .extra
        .get("namespace")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && *s != "minecraft")
    {
        link = format!("{ns}:{link}");
    }
    link
}

/// The texture id used in `#id` references; Blockbench stores it as `id`.
fn texture_id(t: &Texture, index: usize) -> String {
    t.extra
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map_or_else(|| index.to_string(), str::to_owned)
}

/// The single rotation axis of a Java cube (`Cube.rotationAxis`).
fn rotation_axis(rot: [f64; 3]) -> Option<usize> {
    (0..3).find(|i| rot[*i] != 0.0)
}

pub fn compile(project: &Project) -> String {
    let mut used: Vec<Uuid> = Vec::new();
    let mut elements = Vec::new();
    let tex_index = |u: Uuid| project.textures.iter().position(|t| t.uuid == u);
    let (uv_w, uv_h) = project.uv_size(None);

    // Outliner order, like Blockbench's iterate(Outliner.root).
    let mut order = Vec::new();
    bb_core::outliner::visit(&project.outliner, &mut |n, _| order.push(n.uuid()));
    for id in order {
        let Some(Element::Cube(c)) = project.element(id) else {
            continue;
        };
        if !c.export {
            continue;
        }
        let mut el = Map::new();
        if c.name != "cube" {
            el.insert("name".into(), json!(c.name));
        }
        let mut from = c.from;
        let mut to = c.to;
        for i in 0..3 {
            from[i] -= c.inflate;
            to[i] += c.inflate;
        }
        el.insert("from".into(), vec3(from));
        el.insert("to".into(), vec3(to));
        if !c.shade {
            el.insert("shade".into(), json!(false));
        }
        let nonzero = c.rotation.iter().filter(|v| **v != 0.0).count();
        if nonzero > 0 || c.rescale {
            let mut rot = Map::new();
            if nonzero > 1 || c.rotation.iter().any(|v| v.abs() > 45.0) {
                // Free rotation (Minecraft 1.21.11+).
                rot.insert("x".into(), num(c.rotation[0]));
                rot.insert("y".into(), num(c.rotation[1]));
                rot.insert("z".into(), num(c.rotation[2]));
            } else {
                let axis = rotation_axis(c.rotation).unwrap_or(1);
                rot.insert(
                    "angle".into(),
                    num((c.rotation[axis] / 22.5).round() * 22.5),
                );
                rot.insert("axis".into(), json!(["x", "y", "z"][axis]));
            }
            rot.insert("origin".into(), vec3(c.origin));
            if c.rescale {
                rot.insert("rescale".into(), json!(true));
            }
            el.insert("rotation".into(), Value::Object(rot));
        }
        let mut faces = Map::new();
        let mut has_texture = false;
        for dir in FaceDirection::SAVE_ORDER {
            let face = c.face(dir);
            if face.texture == FaceTexture::Disabled {
                continue;
            }
            let mut tag = Map::new();
            if face.enabled {
                let uv = c.effective_uv(dir);
                tag.insert(
                    "uv".into(),
                    json!([
                        num(uv[0] * 16.0 / uv_w),
                        num(uv[1] * 16.0 / uv_h),
                        num(uv[2] * 16.0 / uv_w),
                        num(uv[3] * 16.0 / uv_h)
                    ]),
                );
            }
            if face.rotation != 0.0 {
                tag.insert("rotation".into(), num(face.rotation));
            }
            let texture = match &face.texture {
                FaceTexture::Texture(u) => tex_index(*u).map(|i| {
                    if !used.contains(u) {
                        used.push(*u);
                    }
                    has_texture = true;
                    format!("#{}", texture_id(&project.textures[i], i))
                }),
                _ => None,
            };
            tag.insert(
                "texture".into(),
                json!(texture.unwrap_or_else(|| "#missing".into())),
            );
            if !face.cullface.is_empty() {
                tag.insert("cullface".into(), json!(face.cullface));
            }
            if face.tint >= 0 {
                tag.insert("tintindex".into(), json!(face.tint));
            }
            faces.insert(dir.key().into(), Value::Object(tag));
        }
        if !has_texture {
            el.insert("color".into(), json!(c.color));
        }
        if !faces.is_empty() {
            el.insert("faces".into(), Value::Object(faces));
            elements.push(Value::Object(el));
        }
    }

    let mut model = Map::new();
    if let Some(v) = project
        .extra
        .get("java_block_version")
        .filter(|v| v.is_string())
    {
        model.insert("format_version".into(), v.clone());
    }
    if let Some(credit) = project
        .extra
        .get("credit")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        model.insert("credit".into(), json!(credit));
    }
    if let Some(parent) = project
        .extra
        .get("parent")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        model.insert("parent".into(), json!(parent));
    }
    if project.extra.get("ambientocclusion") == Some(&Value::Bool(false)) {
        model.insert("ambientocclusion".into(), json!(false));
    }
    if project.resolution.width != 16.0 || project.resolution.height != 16.0 {
        model.insert(
            "texture_size".into(),
            json!([
                num(project.resolution.width),
                num(project.resolution.height)
            ]),
        );
    }
    let mut textures = Map::new();
    let textures_only = elements.is_empty();
    for (i, t) in project.textures.iter().enumerate() {
        let link = texture_link(t);
        if t.extra.get("particle") == Some(&Value::Bool(true)) {
            textures.insert("particle".into(), json!(link));
        }
        if !used.contains(&t.uuid) && !textures_only {
            continue;
        }
        let id = texture_id(t, i);
        if id != link.trim_start_matches('#') {
            textures.insert(id, json!(link));
        }
    }
    if !textures.is_empty() {
        model.insert("textures".into(), Value::Object(textures));
    }
    if !elements.is_empty() {
        model.insert("elements".into(), Value::Array(elements));
    }
    if project.extra.get("front_gui_light") == Some(&Value::Bool(true)) {
        model.insert("gui_light".into(), json!("front"));
    }
    if let Some(display) = project
        .extra
        .get("display")
        .filter(|d| d.as_object().is_some_and(|o| !o.is_empty()))
    {
        model.insert("display".into(), display.clone());
    }
    serde_json::to_string_pretty(&Value::Object(model)).expect("JSON values always serialise")
}

/// Default UVs Minecraft derives from the cube position when a face has none.
fn auto_uv(dir: FaceDirection, from: [f64; 3], to: [f64; 3]) -> [f64; 4] {
    match dir {
        FaceDirection::North => [16.0 - to[0], 16.0 - to[1], 16.0 - from[0], 16.0 - from[1]],
        FaceDirection::South => [from[0], 16.0 - to[1], to[0], 16.0 - from[1]],
        FaceDirection::West => [from[2], 16.0 - to[1], to[2], 16.0 - from[1]],
        FaceDirection::East => [16.0 - to[2], 16.0 - to[1], 16.0 - from[2], 16.0 - from[1]],
        FaceDirection::Up => [from[0], from[2], to[0], to[2]],
        FaceDirection::Down => [from[0], 16.0 - to[2], to[0], 16.0 - from[2]],
    }
}

fn f(v: Option<&Value>, d: f64) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(d)
}

fn v3(v: Option<&Value>, d: [f64; 3]) -> [f64; 3] {
    match v.and_then(Value::as_array) {
        Some(a) => [f(a.first(), d[0]), f(a.get(1), d[1]), f(a.get(2), d[2])],
        None => d,
    }
}

/// Finds `textures/<path>.png` for a resource pack model at `model_path`
/// (`.../assets/<ns>/models/block/x.json`).
fn resolve_texture_file(model_path: &Path, link: &str) -> Option<PathBuf> {
    let (namespace, rel) = link.split_once(':').unwrap_or(("minecraft", link));
    let mut dir = model_path.parent()?;
    while dir.file_name().is_some_and(|n| n != "models") {
        dir = dir.parent()?;
    }
    let assets = dir.parent()?.parent()?;
    let candidate = assets
        .join(namespace)
        .join("textures")
        .join(format!("{rel}.png"));
    candidate.exists().then_some(candidate)
}

/// Parses a Java model. `model_path` is used to find texture files in the
/// surrounding resource pack.
pub fn parse(text: &str, model_path: Option<&Path>) -> Result<Project> {
    let value: Value = serde_json::from_str(text)?;
    let Value::Object(model) = value else {
        return Err(invalid("root is not an object"));
    };
    if !model.contains_key("elements")
        && !model.contains_key("textures")
        && !model.contains_key("parent")
    {
        return Err(invalid("no elements, textures or parent"));
    }
    let mut project = Project::new("java_block");
    project.name = model_path
        .and_then(|p| p.file_stem())
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "model".into());
    if let Some(size) = model.get("texture_size").and_then(Value::as_array) {
        project.resolution.width = f(size.first(), 16.0).max(1.0);
        project.resolution.height = f(size.get(1), 16.0).max(1.0);
    }
    for key in ["parent", "credit", "display", "ambientocclusion"] {
        if let Some(v) = model.get(key) {
            project.extra.insert(key.into(), v.clone());
        }
    }
    if let Some(v) = model.get("format_version") {
        project.extra.insert("java_block_version".into(), v.clone());
    }
    if model.get("gui_light").and_then(Value::as_str) == Some("front") {
        project.extra.insert("front_gui_light".into(), json!(true));
    }

    // Textures: key -> link, following "#other" references.
    let mut by_id: Vec<(String, Uuid)> = Vec::new();
    if let Some(Value::Object(textures)) = model.get("textures") {
        let resolve = |key: &str| -> Option<String> {
            let entry = textures.get(key)?;
            let mut link = entry
                .as_str()
                .or_else(|| entry.get("sprite").and_then(Value::as_str))?
                .to_owned();
            if let Some(r) = link.strip_prefix('#')
                && let Some(other) = textures.get(r).and_then(|e| {
                    e.as_str()
                        .or_else(|| e.get("sprite").and_then(Value::as_str))
                })
            {
                link = other.to_owned();
            }
            Some(link)
        };
        let mut by_link: Vec<(String, Uuid)> = Vec::new();
        for key in textures.keys() {
            let Some(link) = resolve(key) else { continue };
            if let Some((_, u)) = by_link.iter().find(|(l, _)| *l == link) {
                by_id.push((key.clone(), *u));
                if key == "particle"
                    && let Some(t) = project.textures.iter_mut().find(|t| t.uuid == *u)
                {
                    t.extra.insert("particle".into(), json!(true));
                }
                continue;
            }
            let short = link.trim_start_matches("minecraft:");
            let (namespace, rel) = short.split_once(':').unwrap_or(("", short));
            let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
            let mut t = Texture {
                name: format!("{name}.png"),
                internal: false,
                ..Default::default()
            };
            t.extra.insert(
                "id".into(),
                json!(if key == "particle" { "particle" } else { key }),
            );
            t.extra.insert("folder".into(), json!(folder));
            t.extra.insert("namespace".into(), json!(namespace));
            if key == "particle" {
                t.extra.insert("particle".into(), json!(true));
            }
            if let Some(file) = model_path.and_then(|p| resolve_texture_file(p, &link)) {
                t.path = Some(file.display().to_string());
            }
            by_link.push((link.clone(), t.uuid));
            by_id.push((key.clone(), t.uuid));
            project.textures.push(t);
        }
    }

    if let Some(Value::Array(elements)) = model.get("elements") {
        for obj in elements {
            let Some(obj) = obj.as_object() else { continue };
            let mut c = Cube {
                name: obj
                    .get("name")
                    .or_else(|| obj.get("__comment"))
                    .and_then(Value::as_str)
                    .unwrap_or("cube")
                    .to_owned(),
                from: v3(obj.get("from"), [0.0; 3]),
                to: v3(obj.get("to"), [16.0; 3]),
                shade: obj.get("shade").and_then(Value::as_bool).unwrap_or(true),
                color: obj.get("color").and_then(Value::as_i64).unwrap_or(0),
                ..Default::default()
            };
            c.origin = [8.0, 8.0, 8.0];
            if let Some(rot) = obj.get("rotation").and_then(Value::as_object) {
                c.origin = v3(rot.get("origin"), c.origin);
                c.rescale = rot.get("rescale").and_then(Value::as_bool).unwrap_or(false);
                if let Some(axis) = rot.get("axis").and_then(Value::as_str) {
                    let i = match axis {
                        "x" => 0,
                        "z" => 2,
                        _ => 1,
                    };
                    c.rotation[i] = f(rot.get("angle"), 0.0);
                } else {
                    c.rotation = [
                        f(rot.get("x"), 0.0),
                        f(rot.get("y"), 0.0),
                        f(rot.get("z"), 0.0),
                    ];
                }
            }
            let faces = obj.get("faces").and_then(Value::as_object);
            let (from, to) = (c.from, c.to);
            for dir in FaceDirection::ALL {
                let face = c.face_mut(dir);
                match faces
                    .and_then(|fs| fs.get(dir.key()))
                    .and_then(Value::as_object)
                {
                    None => {
                        face.texture = FaceTexture::Disabled;
                        face.uv = [0.0; 4];
                    }
                    Some(rf) => {
                        face.uv = match rf.get("uv").and_then(Value::as_array) {
                            Some(uv) => [0, 1, 2, 3].map(|i| {
                                let res = if i % 2 == 0 {
                                    project.resolution.width
                                } else {
                                    project.resolution.height
                                };
                                f(uv.get(i), 0.0) * res / 16.0
                            }),
                            None => {
                                let a = auto_uv(dir, from, to);
                                [0, 1, 2, 3].map(|i| {
                                    let res = if i % 2 == 0 {
                                        project.resolution.width
                                    } else {
                                        project.resolution.height
                                    };
                                    a[i] * res / 16.0
                                })
                            }
                        };
                        face.rotation = f(rf.get("rotation"), 0.0);
                        face.tint = rf.get("tintindex").and_then(Value::as_i64).unwrap_or(-1);
                        face.cullface = rf
                            .get("cullface")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        if let Some(tex) = rf.get("texture").and_then(Value::as_str)
                            && tex != "#missing"
                        {
                            let id = tex.trim_start_matches('#');
                            let uuid = match by_id.iter().find(|(k, _)| k == id) {
                                Some((_, u)) => *u,
                                None => {
                                    let mut t = Texture {
                                        name: format!("#{id}"),
                                        internal: false,
                                        ..Default::default()
                                    };
                                    t.extra.insert("id".into(), json!(id));
                                    let u = t.uuid;
                                    project.textures.push(t);
                                    by_id.push((id.to_owned(), u));
                                    u
                                }
                            };
                            face.texture = FaceTexture::Texture(uuid);
                        }
                    }
                }
            }
            project.add_element(Element::Cube(c), None);
        }
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_uv_matches_minecraft() {
        assert_eq!(
            auto_uv(FaceDirection::Up, [0.0, 0.0, 0.0], [16.0, 16.0, 16.0]),
            [0.0, 0.0, 16.0, 16.0]
        );
        assert_eq!(
            auto_uv(FaceDirection::North, [4.0, 0.0, 0.0], [12.0, 8.0, 1.0]),
            [4.0, 8.0, 12.0, 16.0]
        );
    }

    #[test]
    fn texture_links() {
        let mut t = Texture {
            name: "stone.png".into(),
            ..Default::default()
        };
        assert_eq!(texture_link(&t), "stone");
        t.extra.insert("folder".into(), json!("block"));
        t.extra.insert("namespace".into(), json!("mymod"));
        assert_eq!(texture_link(&t), "mymod:block/stone");
    }
}
