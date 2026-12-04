//! The `.bbmodel` project format, ported from Blockbench's
//! `js/formats/bbmodel.js` (`compile` / `parse`).
//!
//! Every object keeps unknown keys so that animations, meshes, collections and
//! other data Blockrust does not edit yet survive a round trip.

use bb_core::animation::{Animation, Animator, DataPoint, Interpolation, Keyframe};
use bb_core::element::{Cube, CubeFace, Element, FaceDirection, FaceTexture, OtherElement};
use bb_core::mesh::{Mesh, MeshFace};
use bb_core::outliner::OutlinerNode;
use bb_core::project::{FORMAT_VERSION, Meta, Project, Resolution};
use bb_core::{Extra, Group, Texture, Uuid, Vec3d, new_uuid};
use serde_json::{Map, Value, json};

use crate::{Codec, FormatError, Result};

pub struct BbModelCodec;

impl Codec for BbModelCodec {
    fn id(&self) -> &'static str {
        "bbmodel"
    }
    fn extension(&self) -> &'static str {
        "bbmodel"
    }
    fn import(&self, bytes: &[u8]) -> Result<Project> {
        let text = std::str::from_utf8(bytes).map_err(|e| invalid(e.to_string()))?;
        parse(text)
    }
    fn export(&self, project: &Project) -> Result<Vec<u8>> {
        Ok(compile(project, false).into_bytes())
    }
}

fn invalid(reason: impl Into<String>) -> FormatError {
    FormatError::Invalid {
        format: "bbmodel",
        reason: reason.into(),
    }
}

// ---------------------------------------------------------------- reading --

fn f64_of(v: Option<&Value>, default: f64) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(default),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
        _ => default,
    }
}

fn i64_of(v: Option<&Value>, default: i64) -> i64 {
    match v {
        Some(Value::Number(n)) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(default),
        _ => default,
    }
}

fn bool_of(v: Option<&Value>, default: bool) -> bool {
    v.and_then(Value::as_bool).unwrap_or(default)
}

fn str_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::to_owned)
}

fn vec3_of(v: Option<&Value>, default: Vec3d) -> Vec3d {
    match v.and_then(Value::as_array) {
        Some(a) => [
            f64_of(a.first(), default[0]),
            f64_of(a.get(1), default[1]),
            f64_of(a.get(2), default[2]),
        ],
        None => default,
    }
}

fn uuid_of(v: Option<&Value>) -> Uuid {
    v.and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .unwrap_or_else(new_uuid)
}

/// Takes the keys a struct handles out of `obj`, leaving the rest as extras.
fn take(obj: &mut Map<String, Value>, key: &str) -> Option<Value> {
    obj.remove(key)
}

/// Compares Blockbench version strings like `"4.10"` and `"5.0"`.
fn version_lt(a: &str, b: &str) -> bool {
    let parse = |s: &str| {
        s.split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    parse(a) < parse(b)
}

pub fn parse(text: &str) -> Result<Project> {
    let text = text.trim_start_matches('\u{feff}');
    if text.starts_with("<lz>") {
        return Err(FormatError::Unsupported(
            "compressed .bbmodel files (<lz>) are not supported yet".into(),
        ));
    }
    let value: Value = serde_json::from_str(text)?;
    let Value::Object(mut root) = value else {
        return Err(invalid("root is not an object"));
    };

    // --- meta (processHeader + processCompatibility) ---
    let mut meta_obj = match take(&mut root, "meta") {
        Some(Value::Object(m)) => m,
        _ => return Err(invalid("missing \"meta\"")),
    };
    let format_version = str_of(take(&mut meta_obj, "format_version").as_ref())
        .or_else(|| str_of(meta_obj.get("format")))
        .unwrap_or_else(|| "1.0".into());
    let bone_rig = bool_of(meta_obj.get("bone_rig"), false);
    let model_format = str_of(take(&mut meta_obj, "model_format").as_ref()).unwrap_or_else(|| {
        if bone_rig {
            "bedrock_old".into()
        } else {
            "java_block".into()
        }
    });
    let box_uv = bool_of(
        take(&mut meta_obj, "box_uv").as_ref(),
        model_format != "java_block",
    );

    let mut project = Project {
        meta: Meta {
            format_version: format_version.clone(),
            model_format,
            box_uv,
            extra: meta_obj,
        },
        ..Default::default()
    };

    project.name = str_of(take(&mut root, "name").as_ref()).unwrap_or_default();

    if let Some(Value::Object(res)) = take(&mut root, "resolution") {
        project.resolution = Resolution {
            width: f64_of(res.get("width"), 16.0),
            height: f64_of(res.get("height"), 16.0),
        };
    }

    // --- textures (parsed first: faces reference them by index) ---
    if let Some(Value::Array(list)) = take(&mut root, "textures") {
        for t in list {
            if let Value::Object(obj) = t {
                project.textures.push(parse_texture(obj));
            }
        }
    }

    // --- elements ---
    let elements = take(&mut root, "elements").or_else(|| take(&mut root, "cubes"));
    if let Some(Value::Array(list)) = elements {
        for e in list {
            if let Value::Object(obj) = e {
                project
                    .elements
                    .push(parse_element(obj, &project.textures, project.meta.box_uv));
            }
        }
    }

    // --- groups (format 5.0+) ---
    if let Some(Value::Array(list)) = take(&mut root, "groups") {
        for g in list {
            if let Value::Object(obj) = g {
                project.groups.push(parse_group(obj));
            }
        }
    }

    // --- outliner (with legacy inline groups) ---
    if let Some(Value::Array(list)) = take(&mut root, "outliner") {
        project.outliner = parse_outliner(&list, &mut project.groups);
    }
    project.repair_outliner();

    if version_lt(&format_version, FORMAT_VERSION) {
        project.meta.format_version = FORMAT_VERSION.into();
    }

    if let Some(Value::Array(list)) = take(&mut root, "animations") {
        project.animations = list
            .into_iter()
            .filter_map(|a| match a {
                Value::Object(o) => Some(parse_animation(o)),
                _ => None,
            })
            .collect();
    }

    project.extra = root;
    Ok(project)
}

fn parse_animation(mut obj: Map<String, Value>) -> Animation {
    let mut animators = Vec::new();
    if let Some(Value::Object(map)) = take(&mut obj, "animators") {
        for (key, a) in map {
            let Value::Object(mut ao) = a else { continue };
            let keyframes = match take(&mut ao, "keyframes") {
                Some(Value::Array(list)) => list
                    .into_iter()
                    .filter_map(|k| match k {
                        Value::Object(ko) => Some(parse_keyframe(ko)),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            animators.push((
                key,
                Animator {
                    name: str_of(take(&mut ao, "name").as_ref()).unwrap_or_default(),
                    kind: str_of(take(&mut ao, "type").as_ref()).unwrap_or_else(|| "bone".into()),
                    keyframes,
                    extra: ao,
                },
            ));
        }
    }
    Animation {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        name: str_of(take(&mut obj, "name").as_ref()).unwrap_or_else(|| "animation".into()),
        loop_mode: str_of(take(&mut obj, "loop").as_ref()).unwrap_or_else(|| "once".into()),
        override_previous: bool_of(take(&mut obj, "override").as_ref(), false),
        length: f64_of(take(&mut obj, "length").as_ref(), 0.0),
        snapping: f64_of(take(&mut obj, "snapping").as_ref(), 24.0),
        animators,
        extra: obj,
    }
}

fn parse_keyframe(mut obj: Map<String, Value>) -> Keyframe {
    let data_points = match take(&mut obj, "data_points") {
        Some(Value::Array(list)) => list
            .into_iter()
            .filter_map(|d| {
                let Value::Object(mut dobj) = d else {
                    return None;
                };
                let mut values: [String; 3] = Default::default();
                let mut numeric = [false; 3];
                for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
                    match take(&mut dobj, axis) {
                        Some(Value::String(s)) => values[i] = s,
                        Some(Value::Number(n)) => {
                            values[i] = n.to_string();
                            numeric[i] = true;
                        }
                        Some(other) => {
                            // Not a transform value (effects): keep as-is.
                            dobj.insert(axis.into(), other);
                        }
                        None => {}
                    }
                }
                Some(DataPoint {
                    values,
                    numeric,
                    extra: dobj,
                })
            })
            .collect(),
        _ => Vec::new(),
    };
    Keyframe {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        channel: str_of(take(&mut obj, "channel").as_ref()).unwrap_or_else(|| "rotation".into()),
        time: f64_of(take(&mut obj, "time").as_ref(), 0.0),
        interpolation: Interpolation::from_name(
            &str_of(take(&mut obj, "interpolation").as_ref()).unwrap_or_default(),
        ),
        data_points,
        extra: obj,
    }
}

fn parse_texture(mut obj: Map<String, Value>) -> Texture {
    Texture {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        name: str_of(take(&mut obj, "name").as_ref()).unwrap_or_else(|| "texture".into()),
        path: str_of(take(&mut obj, "path").as_ref()),
        relative_path: str_of(take(&mut obj, "relative_path").as_ref()),
        source: str_of(take(&mut obj, "source").as_ref()).filter(|s| !s.is_empty()),
        width: take(&mut obj, "width")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        height: take(&mut obj, "height")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32),
        uv_width: take(&mut obj, "uv_width").and_then(|v| v.as_f64()),
        uv_height: take(&mut obj, "uv_height").and_then(|v| v.as_f64()),
        visible: bool_of(take(&mut obj, "visible").as_ref(), true),
        internal: bool_of(take(&mut obj, "internal").as_ref(), false),
        saved: bool_of(take(&mut obj, "saved").as_ref(), true),
        extra: obj,
    }
}

fn parse_face_texture(v: Option<Value>, textures: &[Texture]) -> FaceTexture {
    match v {
        Some(Value::Null) => FaceTexture::Disabled,
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|i| textures.get(i as usize))
            .map(|t| FaceTexture::Texture(t.uuid))
            .unwrap_or(FaceTexture::Blank),
        // Some exporters write the UUID directly.
        Some(Value::String(s)) => Uuid::parse_str(&s)
            .ok()
            .filter(|u| textures.iter().any(|t| t.uuid == *u))
            .map(FaceTexture::Texture)
            .unwrap_or(FaceTexture::Blank),
        _ => FaceTexture::Blank,
    }
}

fn parse_mesh(mut obj: Map<String, Value>, textures: &[Texture]) -> Mesh {
    take(&mut obj, "type");
    let vertices = match take(&mut obj, "vertices") {
        Some(Value::Object(v)) => v
            .into_iter()
            .map(|(k, p)| (k, vec3_of(Some(&p), [0.0; 3])))
            .collect(),
        _ => Vec::new(),
    };
    let mut faces = Vec::new();
    if let Some(Value::Object(f)) = take(&mut obj, "faces") {
        for (key, face) in f {
            let Value::Object(mut fobj) = face else {
                continue;
            };
            let verts: Vec<String> = match take(&mut fobj, "vertices") {
                Some(Value::Array(a)) => a
                    .into_iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                _ => Vec::new(),
            };
            let uv_obj = match take(&mut fobj, "uv") {
                Some(Value::Object(u)) => u,
                _ => Map::new(),
            };
            let uv = verts
                .iter()
                .map(|k| {
                    let a = uv_obj.get(k).and_then(Value::as_array);
                    let uv = a.map_or([0.0, 0.0], |a| {
                        [f64_of(a.first(), 0.0), f64_of(a.get(1), 0.0)]
                    });
                    (k.clone(), uv)
                })
                .collect();
            let texture = parse_face_texture(take(&mut fobj, "texture"), textures);
            faces.push((
                key,
                MeshFace {
                    vertices: verts,
                    uv,
                    texture,
                    extra: fobj,
                },
            ));
        }
    }
    Mesh {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        name: str_of(take(&mut obj, "name").as_ref()).unwrap_or_else(|| "mesh".into()),
        origin: vec3_of(take(&mut obj, "origin").as_ref(), [0.0; 3]),
        rotation: vec3_of(take(&mut obj, "rotation").as_ref(), [0.0; 3]),
        color: i64_of(take(&mut obj, "color").as_ref(), 0),
        visibility: bool_of(take(&mut obj, "visibility").as_ref(), true),
        export: bool_of(take(&mut obj, "export").as_ref(), true),
        locked: bool_of(take(&mut obj, "locked").as_ref(), false),
        shading: str_of(take(&mut obj, "shading").as_ref()).unwrap_or_else(|| "flat".into()),
        vertices,
        faces,
        extra: obj,
    }
}

fn parse_face(mut obj: Map<String, Value>, textures: &[Texture]) -> CubeFace {
    let uv = match take(&mut obj, "uv") {
        Some(Value::Array(a)) => [
            f64_of(a.first(), 0.0),
            f64_of(a.get(1), 0.0),
            f64_of(a.get(2), 0.0),
            f64_of(a.get(3), 0.0),
        ],
        _ => [0.0; 4],
    };
    let texture = parse_face_texture(take(&mut obj, "texture"), textures);
    CubeFace {
        uv,
        texture,
        rotation: f64_of(take(&mut obj, "rotation").as_ref(), 0.0),
        tint: i64_of(take(&mut obj, "tint").as_ref(), -1),
        cullface: str_of(take(&mut obj, "cullface").as_ref()).unwrap_or_default(),
        enabled: bool_of(take(&mut obj, "enabled").as_ref(), true),
        extra: obj,
    }
}

fn parse_element(
    mut obj: Map<String, Value>,
    textures: &[Texture],
    project_box_uv: bool,
) -> Element {
    let kind = obj
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("cube")
        .to_owned();
    if kind == "mesh" {
        return Element::Mesh(parse_mesh(obj, textures));
    }
    if kind != "cube" {
        let uuid = uuid_of(obj.get("uuid"));
        obj.insert("uuid".into(), json!(uuid.to_string()));
        let name = str_of(obj.get("name")).unwrap_or_else(|| kind.clone());
        return Element::Other(OtherElement {
            uuid,
            kind,
            name,
            data: obj,
        });
    }
    take(&mut obj, "type");
    let mut faces: [CubeFace; 6] = Default::default();
    if let Some(Value::Object(mut fobj)) = take(&mut obj, "faces") {
        for dir in FaceDirection::ALL {
            if let Some(Value::Object(f)) = fobj.remove(dir.key()) {
                faces[dir.index()] = parse_face(f, textures);
            }
        }
    }
    let uv_offset = match take(&mut obj, "uv_offset") {
        Some(Value::Array(a)) => [f64_of(a.first(), 0.0), f64_of(a.get(1), 0.0)],
        _ => [0.0; 2],
    };
    Element::Cube(Cube {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        name: str_of(take(&mut obj, "name").as_ref()).unwrap_or_else(|| "cube".into()),
        from: vec3_of(take(&mut obj, "from").as_ref(), [0.0; 3]),
        to: vec3_of(take(&mut obj, "to").as_ref(), [1.0; 3]),
        origin: vec3_of(take(&mut obj, "origin").as_ref(), [0.0; 3]),
        rotation: vec3_of(take(&mut obj, "rotation").as_ref(), [0.0; 3]),
        inflate: f64_of(take(&mut obj, "inflate").as_ref(), 0.0),
        stretch: vec3_of(take(&mut obj, "stretch").as_ref(), [1.0; 3]),
        box_uv: bool_of(take(&mut obj, "box_uv").as_ref(), project_box_uv),
        uv_offset,
        mirror_uv: bool_of(take(&mut obj, "mirror_uv").as_ref(), false),
        shade: bool_of(take(&mut obj, "shade").as_ref(), true),
        rescale: bool_of(take(&mut obj, "rescale").as_ref(), false),
        locked: bool_of(take(&mut obj, "locked").as_ref(), false),
        visibility: bool_of(take(&mut obj, "visibility").as_ref(), true),
        export: bool_of(take(&mut obj, "export").as_ref(), true),
        autouv: i64_of(take(&mut obj, "autouv").as_ref(), 0),
        color: i64_of(take(&mut obj, "color").as_ref(), 0),
        faces,
        extra: obj,
    })
}

fn parse_group(mut obj: Map<String, Value>) -> Group {
    // These live in the outliner tree, not in the group itself.
    take(&mut obj, "children");
    take(&mut obj, "isOpen");
    take(&mut obj, "parent");
    Group {
        uuid: uuid_of(take(&mut obj, "uuid").as_ref()),
        name: str_of(take(&mut obj, "name").as_ref()).unwrap_or_else(|| "group".into()),
        origin: vec3_of(take(&mut obj, "origin").as_ref(), [0.0; 3]),
        rotation: vec3_of(take(&mut obj, "rotation").as_ref(), [0.0; 3]),
        color: i64_of(take(&mut obj, "color").as_ref(), 0),
        visibility: bool_of(take(&mut obj, "visibility").as_ref(), true),
        export: bool_of(take(&mut obj, "export").as_ref(), true),
        locked: bool_of(take(&mut obj, "locked").as_ref(), false),
        mirror_uv: bool_of(take(&mut obj, "mirror_uv").as_ref(), false),
        extra: obj,
    }
}

fn parse_outliner(list: &[Value], groups: &mut Vec<Group>) -> Vec<OutlinerNode> {
    let mut out = Vec::new();
    for item in list {
        match item {
            Value::String(s) => {
                if let Ok(u) = Uuid::parse_str(s) {
                    out.push(OutlinerNode::Element(u));
                }
            }
            Value::Object(obj) => {
                let mut uuid = obj
                    .get("uuid")
                    .and_then(Value::as_str)
                    .and_then(|s| Uuid::parse_str(s).ok());
                // Legacy (< 5.0): group data is stored inline in the outliner.
                if obj.contains_key("name") {
                    let g = parse_group(obj.clone());
                    uuid = Some(g.uuid);
                    match groups.iter_mut().find(|x| x.uuid == g.uuid) {
                        Some(existing) => *existing = g,
                        None => groups.push(g),
                    }
                }
                let Some(uuid) = uuid else { continue };
                if !groups.iter().any(|g| g.uuid == uuid) {
                    continue; // "Item not found" in Blockbench
                }
                let children = obj
                    .get("children")
                    .or_else(|| obj.get("content"))
                    .and_then(Value::as_array)
                    .map(|c| parse_outliner(c, groups))
                    .unwrap_or_default();
                out.push(OutlinerNode::Group {
                    uuid,
                    is_open: bool_of(obj.get("isOpen"), false),
                    children,
                });
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- writing --

/// Keys that Blockbench writes after `textures` (animations and friends).
const TRAILING_KEYS: &[&str] = &[
    "texture_groups",
    "collections",
    "animations",
    "animation_controllers",
    "animation_variable_placeholders",
    "display",
    "backgrounds",
    "reference_images",
    "timelapse",
    "history",
];

fn num(v: f64) -> Value {
    // Write integral values without a fractional part, like JavaScript does.
    if v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

fn vec3(v: Vec3d) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}

fn extend(target: &mut Map<String, Value>, extra: &Extra) {
    for (k, v) in extra {
        target.entry(k.clone()).or_insert_with(|| v.clone());
    }
}

/// Serialises a project to `.bbmodel` JSON. `minify` writes it on one line;
/// otherwise it is indented with tabs like Blockbench's `compileJSON`.
pub fn compile(project: &Project, minify: bool) -> String {
    let value = to_value(project);
    if minify {
        return serde_json::to_string(&value).expect("JSON values always serialise");
    }
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    serde::Serialize::serialize(&value, &mut ser).expect("JSON values always serialise");
    String::from_utf8(buf).expect("serde_json writes UTF-8")
}

pub fn to_value(project: &Project) -> Value {
    let mut root = Map::new();

    let mut meta = Map::new();
    meta.insert("format_version".into(), json!(FORMAT_VERSION));
    meta.insert("model_format".into(), json!(project.meta.model_format));
    meta.insert("box_uv".into(), json!(project.meta.box_uv));
    extend(&mut meta, &project.meta.extra);
    root.insert("meta".into(), Value::Object(meta));

    root.insert("name".into(), json!(project.name));
    for (k, v) in &project.extra {
        if !TRAILING_KEYS.contains(&k.as_str()) {
            root.insert(k.clone(), v.clone());
        }
    }

    root.insert(
        "resolution".into(),
        json!({ "width": num(project.resolution.width), "height": num(project.resolution.height) }),
    );

    let tex_index = |u: Uuid| project.textures.iter().position(|t| t.uuid == u);
    root.insert(
        "elements".into(),
        Value::Array(
            project
                .elements
                .iter()
                .map(|e| element_value(e, &tex_index))
                .collect(),
        ),
    );
    root.insert(
        "groups".into(),
        Value::Array(project.groups.iter().map(group_value).collect()),
    );
    root.insert("outliner".into(), outliner_value(&project.outliner));
    root.insert(
        "textures".into(),
        Value::Array(project.textures.iter().map(texture_value).collect()),
    );

    for key in TRAILING_KEYS {
        if *key == "animations" && !project.animations.is_empty() {
            root.insert(
                "animations".into(),
                Value::Array(project.animations.iter().map(animation_value).collect()),
            );
        } else if let Some(v) = project.extra.get(*key) {
            root.insert((*key).into(), v.clone());
        }
    }
    Value::Object(root)
}

fn face_value(face: &CubeFace, tex_index: &impl Fn(Uuid) -> Option<usize>) -> Value {
    let mut o = Map::new();
    o.insert(
        "uv".into(),
        Value::Array(face.uv.iter().map(|x| num(*x)).collect()),
    );
    if face.rotation != 0.0 {
        o.insert("rotation".into(), num(face.rotation));
    }
    if face.tint != -1 {
        o.insert("tint".into(), json!(face.tint));
    }
    if !face.cullface.is_empty() {
        o.insert("cullface".into(), json!(face.cullface));
    }
    if !face.enabled {
        o.insert("enabled".into(), json!(false));
    }
    extend(&mut o, &face.extra);
    texture_ref(&face.texture, tex_index, &mut o);
    Value::Object(o)
}

fn element_value(element: &Element, tex_index: &impl Fn(Uuid) -> Option<usize>) -> Value {
    let c = match element {
        Element::Other(o) => return Value::Object(o.data.clone()),
        Element::Mesh(m) => return mesh_value(m, tex_index),
        Element::Cube(c) => c,
    };
    let mut o = Map::new();
    o.insert("name".into(), json!(c.name));
    o.insert("box_uv".into(), json!(c.box_uv));
    o.insert("rescale".into(), json!(c.rescale));
    o.insert("locked".into(), json!(c.locked));
    extend(&mut o, &c.extra);
    o.insert("from".into(), vec3(c.from));
    o.insert("to".into(), vec3(c.to));
    o.insert("autouv".into(), json!(c.autouv));
    o.insert("color".into(), json!(c.color));
    if !c.visibility {
        o.insert("visibility".into(), json!(false));
    }
    if !c.export {
        o.insert("export".into(), json!(false));
    }
    if !c.shade {
        o.insert("shade".into(), json!(false));
    }
    if c.mirror_uv {
        o.insert("mirror_uv".into(), json!(true));
    }
    if c.inflate != 0.0 {
        o.insert("inflate".into(), num(c.inflate));
    }
    if c.stretch != [1.0; 3] {
        o.insert("stretch".into(), vec3(c.stretch));
    }
    if c.rotation != [0.0; 3] {
        o.insert("rotation".into(), vec3(c.rotation));
    }
    o.insert("origin".into(), vec3(c.origin));
    if c.uv_offset != [0.0; 2] {
        o.insert(
            "uv_offset".into(),
            json!([num(c.uv_offset[0]), num(c.uv_offset[1])]),
        );
    }
    let mut faces = Map::new();
    for dir in FaceDirection::SAVE_ORDER {
        faces.insert(dir.key().into(), face_value(c.face(dir), tex_index));
    }
    o.insert("faces".into(), Value::Object(faces));
    o.insert("type".into(), json!("cube"));
    o.insert("uuid".into(), json!(c.uuid.to_string()));
    Value::Object(o)
}

fn texture_ref(
    texture: &FaceTexture,
    tex_index: &impl Fn(Uuid) -> Option<usize>,
    o: &mut Map<String, Value>,
) {
    match texture {
        FaceTexture::Disabled => {
            o.insert("texture".into(), Value::Null);
        }
        FaceTexture::Texture(u) => {
            if let Some(i) = tex_index(*u) {
                o.insert("texture".into(), json!(i));
            }
        }
        FaceTexture::Blank => {}
    }
}

fn mesh_value(m: &Mesh, tex_index: &impl Fn(Uuid) -> Option<usize>) -> Value {
    let mut o = Map::new();
    o.insert("name".into(), json!(m.name));
    o.insert("color".into(), json!(m.color));
    o.insert("origin".into(), vec3(m.origin));
    o.insert("rotation".into(), vec3(m.rotation));
    o.insert("export".into(), json!(m.export));
    o.insert("visibility".into(), json!(m.visibility));
    o.insert("locked".into(), json!(m.locked));
    if m.shading != "flat" {
        o.insert("shading".into(), json!(m.shading));
    }
    extend(&mut o, &m.extra);
    let mut verts = Map::new();
    for (k, p) in &m.vertices {
        verts.insert(k.clone(), vec3(*p));
    }
    o.insert("vertices".into(), Value::Object(verts));
    let mut faces = Map::new();
    for (k, f) in &m.faces {
        let mut fo = Map::new();
        let mut uv = Map::new();
        for v in &f.vertices {
            let [a, b] = f.uv_of(v);
            uv.insert(v.clone(), json!([num(a), num(b)]));
        }
        fo.insert("uv".into(), Value::Object(uv));
        fo.insert("vertices".into(), json!(m.sorted_vertices(f)));
        extend(&mut fo, &f.extra);
        texture_ref(&f.texture, tex_index, &mut fo);
        faces.insert(k.clone(), Value::Object(fo));
    }
    o.insert("faces".into(), Value::Object(faces));
    o.insert("type".into(), json!("mesh"));
    o.insert("uuid".into(), json!(m.uuid.to_string()));
    Value::Object(o)
}

fn animation_value(a: &Animation) -> Value {
    let mut o = Map::new();
    o.insert("uuid".into(), json!(a.uuid.to_string()));
    o.insert("name".into(), json!(a.name));
    o.insert("loop".into(), json!(a.loop_mode));
    o.insert("override".into(), json!(a.override_previous));
    o.insert("length".into(), num(a.length));
    o.insert("snapping".into(), num(a.snapping));
    extend(&mut o, &a.extra);
    let mut animators = Map::new();
    for (key, an) in &a.animators {
        let mut ao = Map::new();
        ao.insert("name".into(), json!(an.name));
        ao.insert("type".into(), json!(an.kind));
        extend(&mut ao, &an.extra);
        ao.insert(
            "keyframes".into(),
            Value::Array(an.keyframes.iter().map(keyframe_value).collect()),
        );
        animators.insert(key.clone(), Value::Object(ao));
    }
    o.insert("animators".into(), Value::Object(animators));
    Value::Object(o)
}

fn keyframe_value(k: &Keyframe) -> Value {
    let mut o = Map::new();
    o.insert("channel".into(), json!(k.channel));
    let points: Vec<Value> = k
        .data_points
        .iter()
        .map(|d| {
            let mut p = Map::new();
            for (i, axis) in ["x", "y", "z"].into_iter().enumerate() {
                if d.values[i].is_empty() && !k.is_transform() {
                    continue;
                }
                let value = match d.values[i].parse::<f64>() {
                    Ok(n) if d.numeric[i] => num(n),
                    _ => json!(d.values[i]),
                };
                p.insert(axis.into(), value);
            }
            extend(&mut p, &d.extra);
            Value::Object(p)
        })
        .collect();
    o.insert("data_points".into(), Value::Array(points));
    o.insert("uuid".into(), json!(k.uuid.to_string()));
    o.insert("time".into(), num(k.time));
    extend(&mut o, &k.extra);
    o.insert("interpolation".into(), json!(k.interpolation.name()));
    Value::Object(o)
}

fn group_value(g: &Group) -> Value {
    let mut o = Map::new();
    o.insert("name".into(), json!(g.name));
    o.insert("origin".into(), vec3(g.origin));
    o.insert("color".into(), json!(g.color));
    if g.rotation != [0.0; 3] {
        o.insert("rotation".into(), vec3(g.rotation));
    }
    extend(&mut o, &g.extra);
    o.insert("uuid".into(), json!(g.uuid.to_string()));
    o.insert("export".into(), json!(g.export));
    o.insert("mirror_uv".into(), json!(g.mirror_uv));
    o.insert("locked".into(), json!(g.locked));
    o.insert("visibility".into(), json!(g.visibility));
    Value::Object(o)
}

fn outliner_value(nodes: &[OutlinerNode]) -> Value {
    Value::Array(
        nodes
            .iter()
            .map(|n| match n {
                OutlinerNode::Element(u) => json!(u.to_string()),
                OutlinerNode::Group {
                    uuid,
                    is_open,
                    children,
                } => json!({
                    "uuid": uuid.to_string(),
                    "isOpen": is_open,
                    "children": outliner_value(children),
                }),
            })
            .collect(),
    )
}

fn texture_value(t: &Texture) -> Value {
    let mut o = Map::new();
    if let Some(p) = &t.path {
        o.insert("path".into(), json!(p));
    }
    o.insert("name".into(), json!(t.name));
    extend(&mut o, &t.extra);
    if let Some(w) = t.width {
        o.insert("width".into(), json!(w));
    }
    if let Some(h) = t.height {
        o.insert("height".into(), json!(h));
    }
    if let Some(w) = t.uv_width {
        o.insert("uv_width".into(), num(w));
    }
    if let Some(h) = t.uv_height {
        o.insert("uv_height".into(), num(h));
    }
    o.insert("visible".into(), json!(t.visible));
    o.insert("internal".into(), json!(t.internal));
    o.insert("saved".into(), json!(t.saved));
    o.insert("uuid".into(), json!(t.uuid.to_string()));
    if let Some(p) = &t.relative_path {
        o.insert("relative_path".into(), json!(p));
    }
    if let Some(s) = &t.source {
        o.insert("source".into(), json!(s));
    }
    Value::Object(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(version_lt("4.10", "5.0"));
        assert!(version_lt("4.9", "4.10"));
        assert!(!version_lt("5.0", "5.0"));
    }

    #[test]
    fn integral_numbers_have_no_fraction() {
        assert_eq!(num(8.0).to_string(), "8");
        assert_eq!(num(0.5).to_string(), "0.5");
        assert_eq!(num(-3.0).to_string(), "-3");
    }
}
