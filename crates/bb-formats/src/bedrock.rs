//! Bedrock Edition entity geometry (`.geo.json`), ported from Blockbench's
//! `js/formats/bedrock/bedrock.js` (`compileCube`, `compileGroup`,
//! `parseCube`, `parseBone`).
//!
//! Bedrock mirrors the X axis relative to Blockbench, so X positions and the
//! X/Y rotation components flip sign on the way in and out.

use bb_core::element::{Cube, Element, FaceDirection, FaceTexture, OtherElement};
use bb_core::outliner::{self, OutlinerNode};
use bb_core::project::Project;
use bb_core::{Group, Uuid, Vec3d, new_uuid};
use serde_json::{Map, Value, json};

use crate::{Codec, FormatError, Result};

pub struct BedrockGeometryCodec;

impl Codec for BedrockGeometryCodec {
    fn id(&self) -> &'static str {
        "bedrock_geometry"
    }
    fn extension(&self) -> &'static str {
        "geo.json"
    }
    fn import(&self, bytes: &[u8]) -> Result<Project> {
        let text = std::str::from_utf8(bytes).map_err(|e| invalid(e.to_string()))?;
        parse(text)
    }
    fn export(&self, project: &Project) -> Result<Vec<u8>> {
        Ok(compile(project).into_bytes())
    }
}

fn invalid(reason: impl Into<String>) -> FormatError {
    FormatError::Invalid {
        format: "Bedrock geometry",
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

fn arr(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}

/// `getFormatVersion`: the lowest version that supports what the model uses.
fn format_version(project: &Project) -> &'static str {
    let face_rotation = project
        .elements
        .iter()
        .filter_map(Element::as_cube)
        .any(|c| !c.box_uv && c.faces.iter().any(|f| f.rotation != 0.0));
    if face_rotation {
        "1.21.0"
    } else if project.groups.iter().any(|g| {
        g.extra
            .get("bedrock_binding")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    }) {
        "1.16.0"
    } else {
        "1.12.0"
    }
}

fn compile_cube(c: &Cube, bone_mirror: bool) -> Value {
    let size = c.size();
    let mut t = Map::new();
    let mut origin = c.from;
    origin[0] = -(origin[0] + size[0]);
    t.insert("origin".into(), arr(&origin));
    t.insert("size".into(), arr(&size));
    if c.inflate != 0.0 {
        t.insert("inflate".into(), num(c.inflate));
    }
    if c.rotation != [0.0; 3] {
        let mut pivot = c.origin;
        pivot[0] *= -1.0;
        t.insert("pivot".into(), arr(&pivot));
        t.insert(
            "rotation".into(),
            arr(&[-c.rotation[0], -c.rotation[1], c.rotation[2]]),
        );
    }
    if c.box_uv {
        t.insert("uv".into(), arr(&c.uv_offset));
        if c.mirror_uv != bone_mirror {
            t.insert("mirror".into(), json!(c.mirror_uv));
        }
    } else {
        let mut uv = Map::new();
        for dir in FaceDirection::SAVE_ORDER {
            let face = c.face(dir);
            if face.texture == FaceTexture::Disabled {
                continue;
            }
            let [u1, v1, u2, v2] = face.uv;
            let (mut start, mut size) = ([u1, v1], [u2 - u1, v2 - v1]);
            if matches!(dir, FaceDirection::Up | FaceDirection::Down) {
                start = [start[0] + size[0], start[1] + size[1]];
                size = [-size[0], -size[1]];
            }
            let mut f = Map::new();
            f.insert("uv".into(), arr(&start));
            f.insert("uv_size".into(), arr(&size));
            if face.rotation != 0.0 {
                f.insert("uv_rotation".into(), num(face.rotation));
            }
            if let Some(m) = face
                .extra
                .get("material_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                f.insert("material_instance".into(), json!(m));
            }
            uv.insert(dir.key().into(), Value::Object(f));
        }
        t.insert("uv".into(), Value::Object(uv));
    }
    Value::Object(t)
}

fn compile_group(
    project: &Project,
    uuid: Uuid,
    parent: Option<&str>,
    children: &[OutlinerNode],
) -> Option<Value> {
    let g = project.group(uuid)?;
    let mut bone = Map::new();
    bone.insert("name".into(), json!(g.name));
    if let Some(p) = parent {
        bone.insert("parent".into(), json!(p));
    }
    let mut pivot = g.origin;
    pivot[0] *= -1.0;
    bone.insert("pivot".into(), arr(&pivot));
    if g.rotation != [0.0; 3] {
        bone.insert(
            "rotation".into(),
            arr(&[-g.rotation[0], -g.rotation[1], g.rotation[2]]),
        );
    }
    if let Some(b) = g
        .extra
        .get("bedrock_binding")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        bone.insert("binding".into(), json!(b));
    }
    if g.extra.get("reset") == Some(&Value::Bool(true)) {
        bone.insert("reset".into(), json!(true));
    }
    if g.mirror_uv && project.meta.box_uv {
        bone.insert("mirror".into(), json!(true));
    }
    if let Some(m) = g
        .extra
        .get("material")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        bone.insert("material".into(), json!(m));
    }
    let bone_mirror = bone.get("mirror") == Some(&Value::Bool(true));
    let mut cubes = Vec::new();
    let mut locators = Map::new();
    for child in children {
        let OutlinerNode::Element(id) = child else {
            continue;
        };
        match project.element(*id) {
            Some(Element::Cube(c)) if c.export => cubes.push(compile_cube(c, bone_mirror)),
            Some(Element::Other(o)) if o.kind == "locator" || o.kind == "null_object" => {
                let pos_key = if o.kind == "locator" {
                    "position"
                } else {
                    "from"
                };
                let mut pos = vec3_of(o.data.get(pos_key));
                pos[0] *= -1.0;
                let rot = vec3_of(o.data.get("rotation"));
                let key = if o.kind == "null_object" {
                    format!("_null_{}", o.name)
                } else {
                    o.name.clone()
                };
                let value = if o.kind == "locator" && rot != [0.0; 3] {
                    json!({"offset": arr(&pos), "rotation": arr(&[-rot[0], -rot[1], rot[2]])})
                } else {
                    arr(&pos)
                };
                locators.insert(key, value);
            }
            _ => {}
        }
    }
    if !cubes.is_empty() {
        bone.insert("cubes".into(), Value::Array(cubes));
    }
    if !locators.is_empty() {
        bone.insert("locators".into(), Value::Object(locators));
    }
    Some(Value::Object(bone))
}

fn vec3_of(v: Option<&Value>) -> Vec3d {
    match v.and_then(Value::as_array) {
        Some(a) => [0, 1, 2].map(|i| a.get(i).and_then(Value::as_f64).unwrap_or(0.0)),
        None => [0.0; 3],
    }
}

/// Visible box `[width, height, y offset]` stored by Blockbench.
fn visible_box(project: &Project) -> [f64; 3] {
    let v = vec3_of(project.extra.get("visible_box"));
    if v == [0.0; 3] { [1.0, 1.0, 0.0] } else { v }
}

pub fn compile(project: &Project) -> String {
    let identifier = project
        .extra
        .get("model_identifier")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if project.name.is_empty() {
                "unknown".into()
            } else {
                project.name.clone()
            }
        });
    let mut bones = Vec::new();

    // Loose root elements go into a generated "bb_main" bone.
    let loose: Vec<OutlinerNode> = project
        .outliner
        .iter()
        .filter(|n| matches!(n, OutlinerNode::Element(_)))
        .cloned()
        .collect();
    if !loose.is_empty() {
        let mut tmp = project.clone();
        let main = Group {
            name: "bb_main".into(),
            ..Default::default()
        };
        let main_id = main.uuid;
        tmp.groups.push(main);
        if let Some(bone) = compile_group(&tmp, main_id, None, &loose) {
            bones.push(bone);
        }
    }
    fn walk(
        project: &Project,
        nodes: &[OutlinerNode],
        parent: Option<&str>,
        bones: &mut Vec<Value>,
    ) {
        for node in nodes {
            if let OutlinerNode::Group { uuid, children, .. } = node {
                let Some(g) = project.group(*uuid) else {
                    continue;
                };
                if let Some(bone) = compile_group(project, *uuid, parent, children) {
                    bones.push(bone);
                }
                walk(project, children, Some(&g.name), bones);
            }
        }
    }
    walk(project, &project.outliner, None, &mut bones);

    let vb = visible_box(project);
    let mut description = Map::new();
    description.insert("identifier".into(), json!(format!("geometry.{identifier}")));
    description.insert("texture_width".into(), num(project.resolution.width));
    description.insert("texture_height".into(), num(project.resolution.height));
    if !bones.is_empty() {
        description.insert("visible_bounds_width".into(), num(vb[0]));
        description.insert("visible_bounds_height".into(), num(vb[1]));
        description.insert("visible_bounds_offset".into(), json!([0, num(vb[2]), 0]));
    }
    let mut geo = Map::new();
    geo.insert("description".into(), Value::Object(description));
    if !bones.is_empty() {
        geo.insert("bones".into(), Value::Array(bones));
    }
    let root = json!({
        "format_version": format_version(project),
        "minecraft:geometry": [Value::Object(geo)],
    });
    serde_json::to_string_pretty(&root).expect("JSON values always serialise")
}

// ------------------------------------------------------------------ import --

fn parse_cube(s: &Map<String, Value>, group: &Group, bone_inflate: Option<f64>) -> Cube {
    let size = vec3_of(s.get("size"));
    let origin = vec3_of(s.get("origin"));
    let rot = vec3_of(s.get("rotation"));
    let mut pivot = vec3_of(s.get("pivot"));
    pivot[0] *= -1.0;
    let mut from = origin;
    from[0] = -(from[0] + size[0]);
    let mut c = Cube {
        name: s
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(&group.name)
            .to_owned(),
        color: group.color,
        rotation: [-rot[0], -rot[1], rot[2]],
        origin: pivot,
        from,
        to: [from[0] + size[0], from[1] + size[1], from[2] + size[2]],
        mirror_uv: s
            .get("mirror")
            .and_then(Value::as_bool)
            .unwrap_or(group.mirror_uv),
        inflate: s
            .get("inflate")
            .and_then(Value::as_f64)
            .or(bone_inflate)
            .unwrap_or(0.0),
        ..Default::default()
    };
    match s.get("uv") {
        Some(Value::Array(uv)) => {
            c.box_uv = true;
            c.uv_offset = [0, 1].map(|i| uv.get(i).and_then(Value::as_f64).unwrap_or(0.0));
            c.apply_box_uv();
        }
        Some(Value::Object(faces)) => {
            c.box_uv = false;
            for dir in FaceDirection::ALL {
                let face = c.face_mut(dir);
                match faces.get(dir.key()).and_then(Value::as_object) {
                    Some(f) => {
                        let uv = f.get("uv").and_then(Value::as_array);
                        let start = [0, 1].map(|i| {
                            uv.and_then(|a| a.get(i))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0)
                        });
                        let sz = f.get("uv_size").and_then(Value::as_array);
                        let mut size = [0, 1].map(|i| {
                            sz.and_then(|a| a.get(i))
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0)
                        });
                        let mut start = start;
                        if matches!(dir, FaceDirection::Up | FaceDirection::Down) {
                            start = [start[0] + size[0], start[1] + size[1]];
                            size = [-size[0], -size[1]];
                        }
                        face.uv = [start[0], start[1], start[0] + size[0], start[1] + size[1]];
                        face.rotation = f.get("uv_rotation").and_then(Value::as_f64).unwrap_or(0.0);
                        if let Some(m) = f.get("material_instance") {
                            face.extra.insert("material_name".into(), m.clone());
                        }
                    }
                    None => {
                        face.texture = FaceTexture::Disabled;
                        face.uv = [0.0; 4];
                    }
                }
            }
        }
        _ => {}
    }
    c
}

pub fn parse(text: &str) -> Result<Project> {
    let value: Value = serde_json::from_str(text)?;
    // 1.12+: {"minecraft:geometry": [...]}; 1.8: {"geometry.name": {...}}.
    let (geo, identifier) =
        if let Some(list) = value.get("minecraft:geometry").and_then(Value::as_array) {
            let g = list.first().ok_or_else(|| invalid("empty geometry list"))?;
            let id = g
                .pointer("/description/identifier")
                .and_then(Value::as_str)
                .unwrap_or("geometry.unknown")
                .to_owned();
            (g.clone(), id)
        } else if let Some((key, g)) = value
            .as_object()
            .and_then(|o| o.iter().find(|(k, _)| k.starts_with("geometry.")))
        {
            let mut g = g.clone();
            // Old field names.
            if let Some(o) = g.as_object_mut() {
                let tw = o.get("texturewidth").cloned();
                let th = o.get("textureheight").cloned();
                o.insert(
                    "description".into(),
                    json!({"texture_width": tw, "texture_height": th}),
                );
            }
            (g, key.split(':').next().unwrap_or(key).to_owned())
        } else {
            return Err(invalid("no minecraft:geometry"));
        };

    let mut project = Project::new("bedrock");
    project.meta.box_uv = true;
    let name = identifier.trim_start_matches("geometry.").to_owned();
    project.name = name.clone();
    project.extra.insert("model_identifier".into(), json!(name));
    if let Some(w) = geo
        .pointer("/description/texture_width")
        .and_then(Value::as_f64)
    {
        project.resolution.width = w;
    }
    if let Some(h) = geo
        .pointer("/description/texture_height")
        .and_then(Value::as_f64)
    {
        project.resolution.height = h;
    }
    if let (Some(w), Some(h)) = (
        geo.pointer("/description/visible_bounds_width")
            .and_then(Value::as_f64),
        geo.pointer("/description/visible_bounds_height")
            .and_then(Value::as_f64),
    ) {
        let off = geo
            .pointer("/description/visible_bounds_offset/1")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        project
            .extra
            .insert("visible_box".into(), json!([w, h, off]));
    }

    let mut bone_ids: Vec<(String, Uuid)> = Vec::new();
    let bones = geo
        .get("bones")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut parents: Vec<(Uuid, Option<String>)> = Vec::new();
    for (i, b) in bones.iter().enumerate() {
        let Some(b) = b.as_object() else { continue };
        let mut origin = vec3_of(b.get("pivot"));
        origin[0] *= -1.0;
        let rot = vec3_of(b.get("rotation"));
        let mut group = Group {
            name: b
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("bone")
                .to_owned(),
            origin,
            rotation: [-rot[0], -rot[1], rot[2]],
            color: (i % bb_core::MARKER_COLORS.len()) as i64,
            mirror_uv: b.get("mirror").and_then(Value::as_bool).unwrap_or(false),
            ..Default::default()
        };
        for (src, dst) in [
            ("binding", "bedrock_binding"),
            ("material", "material"),
            ("reset", "reset"),
        ] {
            if let Some(v) = b.get(src) {
                group.extra.insert(dst.into(), v.clone());
            }
        }
        let gid = project.add_group(group.clone(), None);
        bone_ids.push((group.name.to_lowercase(), gid));
        parents.push((
            gid,
            b.get("parent")
                .and_then(Value::as_str)
                .map(str::to_lowercase),
        ));
        let inflate = b.get("inflate").and_then(Value::as_f64);
        for s in b
            .get("cubes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(s) = s.as_object() {
                let cube = parse_cube(s, &group, inflate);
                project.add_element(Element::Cube(cube), Some(gid));
            }
        }
        if let Some(locs) = b.get("locators").and_then(Value::as_object) {
            for (key, loc) in locs {
                let (mut pos, mut rot) = match loc {
                    Value::Array(_) => (vec3_of(Some(loc)), [0.0; 3]),
                    _ => (vec3_of(loc.get("offset")), vec3_of(loc.get("rotation"))),
                };
                pos[0] *= -1.0;
                rot[0] *= -1.0;
                rot[1] *= -1.0;
                let uuid = new_uuid();
                let (kind, name, pos_key) = match key.strip_prefix("_null_") {
                    Some(n) if loc.is_array() => ("null_object", n.to_owned(), "from"),
                    _ => ("locator", key.clone(), "position"),
                };
                let mut data = Map::new();
                data.insert("name".into(), json!(name));
                data.insert(pos_key.into(), arr(&pos));
                if kind == "locator" {
                    data.insert("rotation".into(), arr(&rot));
                }
                data.insert("type".into(), json!(kind));
                data.insert("uuid".into(), json!(uuid.to_string()));
                project.add_element(
                    Element::Other(OtherElement {
                        uuid,
                        kind: kind.into(),
                        name,
                        data,
                    }),
                    Some(gid),
                );
            }
        }
    }
    // Re-parent bones by name, after all of them exist.
    for (gid, parent) in parents {
        let Some(parent) = parent else { continue };
        if let Some((_, pid)) = bone_ids.iter().find(|(n, _)| *n == parent)
            && outliner::find(&project.outliner, *pid).is_some()
        {
            project.move_node(gid, Some(*pid), None);
        }
    }
    let cubes: Vec<&Cube> = project
        .elements
        .iter()
        .filter_map(Element::as_cube)
        .collect();
    project.meta.box_uv = cubes.iter().filter(|c| c.box_uv).count() * 2 > cubes.len();
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flips_x_both_ways() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                name: "body".into(),
                origin: [2.0, 24.0, 0.0],
                rotation: [10.0, 20.0, 30.0],
                ..Default::default()
            },
            None,
        );
        p.add_element(
            Element::Cube(Cube {
                from: [1.0, 0.0, 0.0],
                to: [4.0, 2.0, 1.0],
                box_uv: true,
                ..Default::default()
            }),
            Some(g),
        );
        let text = compile(&p);
        let v: Value = serde_json::from_str(&text).unwrap();
        let bone = &v["minecraft:geometry"][0]["bones"][0];
        assert_eq!(bone["pivot"], json!([-2, 24, 0]));
        assert_eq!(bone["rotation"], json!([-10, -20, 30]));
        assert_eq!(bone["cubes"][0]["origin"], json!([-4, 0, 0]));

        let back = parse(&text).unwrap();
        let g2 = &back.groups[0];
        assert_eq!(g2.origin, [2.0, 24.0, 0.0]);
        assert_eq!(g2.rotation, [10.0, 20.0, 30.0]);
        let c = back.elements[0].as_cube().unwrap();
        assert_eq!((c.from, c.to), ([1.0, 0.0, 0.0], [4.0, 2.0, 1.0]));
    }
}
