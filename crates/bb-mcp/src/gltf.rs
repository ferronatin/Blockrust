//! glTF 2.0 export (`.gltf` with embedded data, or binary `.glb`): one node
//! per bone with its cubes and meshes as a textured mesh, the pixel texture
//! with nearest filtering, and every animation baked to keyframes at 24 fps.
//! Opens in Blender, Unity, Godot, three.js and model viewers. 16 model
//! units = 1 metre (one Minecraft block).

use std::collections::HashMap;

use base64::Engine;
use bb_anim::sample::Sampler;
use bb_core::transform::{TransformCache, rotation_quat};
use bb_core::{Element, FaceDirection, FaceTexture, Project, Uuid};
use bb_render::mesh::{face_corners, face_uv_corners};
use glam::{Mat4, Quat, Vec3};
use serde_json::{Value, json};

const FPS: f64 = 24.0;

#[derive(Default)]
struct Buf {
    data: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Buf {
    fn align(&mut self) {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
    }

    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align();
        let offset = self.data.len();
        self.data.extend_from_slice(bytes);
        let mut v = json!({"buffer": 0, "byteOffset": offset, "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.views.len() - 1
    }

    fn floats(
        &mut self,
        values: &[f32],
        comps: usize,
        ty: &str,
        target: Option<u32>,
        minmax: bool,
    ) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, target);
        let count = values.len() / comps;
        let mut a = json!({"bufferView": view, "componentType": 5126, "count": count, "type": ty});
        if minmax && count > 0 {
            let mut min = vec![f32::MAX; comps];
            let mut max = vec![f32::MIN; comps];
            for c in values.chunks(comps) {
                for i in 0..comps {
                    min[i] = min[i].min(c[i]);
                    max[i] = max[i].max(c[i]);
                }
            }
            a["min"] = json!(min);
            a["max"] = json!(max);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn indices(&mut self, values: &[u32]) -> usize {
        let bytes: Vec<u8> = values.iter().flat_map(|f| f.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(34963));
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": values.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }
}

#[derive(Default)]
struct Geo {
    pos: Vec<f32>,
    nrm: Vec<f32>,
    uv: Vec<f32>,
    idx: Vec<u32>,
}

impl Geo {
    fn vertex(&mut self, p: Vec3, n: Vec3, uv: [f32; 2]) -> u32 {
        self.pos.extend_from_slice(&[p.x, p.y, p.z]);
        self.nrm.extend_from_slice(&[n.x, n.y, n.z]);
        self.uv.extend_from_slice(&uv);
        (self.pos.len() / 3 - 1) as u32
    }
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}

fn texture_png(project: &Project) -> Option<Vec<u8>> {
    let src = project.textures.first()?.source.as_deref()?;
    let b64 = src.split_once(";base64,")?.1;
    base64::engine::general_purpose::STANDARD.decode(b64).ok()
}

/// Builds the glTF JSON and its binary buffer.
fn build(project: &Project) -> (Value, Vec<u8>) {
    let rig = project.is_bone_rig();
    let cache = TransformCache::new(project);
    let texture = project.textures.first();
    let (uw, uh) = project.uv_size(texture);
    // Which bone each element belongs to (None: the model root).
    let owner = |uuid: Uuid| -> Option<Uuid> {
        if !rig {
            return None;
        }
        project
            .parent_of(uuid)
            .filter(|p| project.group(*p).is_some())
    };
    let mut geos: HashMap<Option<Uuid>, Geo> = HashMap::new();
    for e in &project.elements {
        let bone = owner(e.uuid());
        let inv = bone.map_or(Mat4::IDENTITY, |b| cache.group_matrix(b).inverse());
        let g = geos.entry(bone).or_default();
        match e {
            Element::Cube(c) => {
                if !c.visibility || !c.export {
                    continue;
                }
                let m = inv * cache.cube_matrix(c);
                let rot = Mat4::from_quat(m.to_scale_rotation_translation().1);
                let (from, to) = bb_core::transform::cube_local_bounds(c);
                for dir in FaceDirection::ALL {
                    let face = c.face(dir);
                    if !face.enabled || face.texture == FaceTexture::Disabled {
                        continue;
                    }
                    let corners = face_corners(dir, from, to);
                    let uvs = face_uv_corners(c, dir);
                    let n = rot
                        .transform_vector3(Vec3::from(dir.normal()))
                        .normalize_or_zero();
                    let base: Vec<u32> = (0..4)
                        .map(|i| {
                            g.vertex(
                                m.transform_point3(corners[i]),
                                n,
                                [(uvs[i][0] / uw) as f32, (uvs[i][1] / uh) as f32],
                            )
                        })
                        .collect();
                    g.idx
                        .extend_from_slice(&[base[0], base[2], base[1], base[2], base[3], base[1]]);
                }
            }
            Element::Mesh(mesh) => {
                if !mesh.visibility || !mesh.export {
                    continue;
                }
                let m = inv * cache.mesh_matrix(mesh);
                let rot = Mat4::from_quat(m.to_scale_rotation_translation().1);
                for (_, face) in &mesh.faces {
                    if face.texture == FaceTexture::Disabled {
                        continue;
                    }
                    let nn = mesh.normal(face);
                    let n = rot
                        .transform_vector3(Vec3::new(nn.x as f32, nn.y as f32, nn.z as f32))
                        .normalize_or_zero();
                    for tri in mesh.triangles(face) {
                        for k in tri {
                            let p = mesh.vertex(k).unwrap_or_default();
                            let uv = face.uv_of(k);
                            let i = g.vertex(
                                m.transform_point3(Vec3::new(p.x as f32, p.y as f32, p.z as f32)),
                                n,
                                [(uv[0] / uw) as f32, (uv[1] / uh) as f32],
                            );
                            g.idx.push(i);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let mut buf = Buf::default();
    let mut meshes = Vec::new();
    let mut mesh_of: HashMap<Option<Uuid>, usize> = HashMap::new();
    let has_tex = texture_png(project).is_some();
    for (bone, g) in &geos {
        if g.idx.is_empty() {
            continue;
        }
        let p = buf.floats(&g.pos, 3, "VEC3", Some(34962), true);
        let n = buf.floats(&g.nrm, 3, "VEC3", Some(34962), false);
        let t = buf.floats(&g.uv, 2, "VEC2", Some(34962), false);
        let i = buf.indices(&g.idx);
        let mut prim =
            json!({"attributes": {"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}, "indices": i});
        if has_tex {
            prim["material"] = json!(0);
        }
        let name = bone
            .and_then(|b| project.group(b))
            .map_or("model".to_owned(), |g| g.name.clone());
        meshes.push(json!({"name": name, "primitives": [prim]}));
        mesh_of.insert(*bone, meshes.len() - 1);
    }

    // Nodes: 0 = scene root (scale 1/16), then one per bone.
    let mut nodes: Vec<Value> =
        vec![json!({"name": project.name, "scale": [0.0625, 0.0625, 0.0625], "children": []})];
    let mut node_of: HashMap<Uuid, usize> = HashMap::new();
    if let Some(m) = mesh_of.get(&None) {
        nodes.push(json!({"name": "root_cubes", "mesh": m}));
        let i = nodes.len() - 1;
        nodes[0]["children"]
            .as_array_mut()
            .expect("array")
            .push(json!(i));
    }
    fn walk(
        project: &Project,
        list: &[bb_core::OutlinerNode],
        parent: usize,
        parent_origin: Vec3,
        nodes: &mut Vec<Value>,
        node_of: &mut HashMap<Uuid, usize>,
        mesh_of: &HashMap<Option<Uuid>, usize>,
    ) {
        for n in list {
            if let bb_core::OutlinerNode::Group { uuid, children, .. } = n {
                let Some(g) = project.group(*uuid) else {
                    continue;
                };
                let origin = v3(g.origin);
                let t = origin - parent_origin;
                let q = rotation_quat(g.rotation);
                let mut node = json!({"name": g.name, "translation": [t.x, t.y, t.z], "rotation": [q.x, q.y, q.z, q.w]});
                if let Some(m) = mesh_of.get(&Some(*uuid)) {
                    node["mesh"] = json!(m);
                }
                nodes.push(node);
                let i = nodes.len() - 1;
                node_of.insert(*uuid, i);
                let entry = nodes[parent].as_object_mut().expect("object");
                entry
                    .entry("children")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                    .expect("array")
                    .push(json!(i));
                walk(project, children, i, origin, nodes, node_of, mesh_of);
            }
        }
    }
    if rig {
        walk(
            project,
            &project.outliner,
            0,
            Vec3::ZERO,
            &mut nodes,
            &mut node_of,
            &mesh_of,
        );
    }

    // Animations, baked.
    let mut animations = Vec::new();
    if rig {
        for anim in &project.animations {
            let length = if anim.length > 0.0 {
                anim.length
            } else {
                anim.max_keyframe_time()
            };
            if length <= 0.0 {
                continue;
            }
            let steps = (length * FPS).ceil().max(1.0) as usize;
            let times: Vec<f32> = (0..=steps)
                .map(|i| ((i as f64 / FPS).min(length)) as f32)
                .collect();
            let time_acc = buf.floats(&times, 1, "SCALAR", None, true);
            let mut samplers = Vec::new();
            let mut channels = Vec::new();
            let mut sampler = Sampler::default();
            for g in &project.groups {
                let Some(node) = node_of.get(&g.uuid).copied() else {
                    continue;
                };
                if anim.animator(g.uuid).is_none() {
                    continue;
                }
                let parent_origin = project
                    .parent_of(g.uuid)
                    .and_then(|p| project.group(p))
                    .map_or(Vec3::ZERO, |p| v3(p.origin));
                let (mut tr, mut ro, mut sc) = (Vec::new(), Vec::new(), Vec::new());
                for t in &times {
                    let p = sampler.bone(anim, g.uuid, *t as f64).unwrap_or_default();
                    let pos = v3(g.origin) - parent_origin + v3(p.position);
                    let q: Quat = rotation_quat([
                        g.rotation[0] + p.rotation[0],
                        g.rotation[1] + p.rotation[1],
                        g.rotation[2] + p.rotation[2],
                    ]);
                    tr.extend_from_slice(&[pos.x, pos.y, pos.z]);
                    ro.extend_from_slice(&[q.x, q.y, q.z, q.w]);
                    sc.extend_from_slice(&[
                        p.scale[0] as f32,
                        p.scale[1] as f32,
                        p.scale[2] as f32,
                    ]);
                }
                for (path, data, comps, ty) in [
                    ("translation", tr, 3, "VEC3"),
                    ("rotation", ro, 4, "VEC4"),
                    ("scale", sc, 3, "VEC3"),
                ] {
                    let out = buf.floats(&data, comps, ty, None, false);
                    samplers
                        .push(json!({"input": time_acc, "output": out, "interpolation": "LINEAR"}));
                    channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": path}}));
                }
            }
            if !channels.is_empty() {
                let short = anim.name.rsplit('.').next().unwrap_or(&anim.name);
                animations.push(json!({"name": short, "samplers": samplers, "channels": channels}));
            }
        }
    }

    let mut root = json!({
        "asset": {"version": "2.0", "generator": "Blockrust"},
        "scene": 0,
        "scenes": [{"name": project.name, "nodes": [0]}],
        "nodes": nodes,
        "meshes": meshes,
    });
    if let Some(png) = texture_png(project) {
        let view = buf.view(&png, None);
        root["images"] = json!([{"bufferView": view, "mimeType": "image/png", "name": "texture"}]);
        root["samplers"] =
            json!([{"magFilter": 9728, "minFilter": 9728, "wrapS": 33071, "wrapT": 33071}]);
        root["textures"] = json!([{"source": 0, "sampler": 0}]);
        root["materials"] = json!([{
            "name": "pixels",
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 1.0},
            "alphaMode": "MASK", "alphaCutoff": 0.5, "doubleSided": true
        }]);
    }
    if !animations.is_empty() {
        root["animations"] = json!(animations);
    }
    buf.align();
    root["bufferViews"] = json!(buf.views);
    root["accessors"] = json!(buf.accessors);
    (root, buf.data)
}

/// `.gltf` with the buffer embedded as a data URI.
pub fn to_gltf(project: &Project) -> String {
    let (mut root, data) = build(project);
    root["buffers"] = json!([{"byteLength": data.len(), "uri": format!("data:application/octet-stream;base64,{}", base64::engine::general_purpose::STANDARD.encode(&data))}]);
    serde_json::to_string_pretty(&root).unwrap_or_default()
}

/// Binary `.glb`.
pub fn to_glb(project: &Project) -> Vec<u8> {
    let (mut root, data) = build(project);
    root["buffers"] = json!([{"byteLength": data.len()}]);
    let mut json_bytes = serde_json::to_vec(&root).unwrap_or_default();
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }
    let mut bin = data;
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_mob_with_bones_and_animations() {
        let (p, _, _) = crate::minecraft::build(
            &json!({"name": "Pig", "template": "quadruped", "build": "pig"}),
        )
        .unwrap();
        let (root, data) = build(&p);
        assert!(root["nodes"].as_array().unwrap().len() >= 8);
        assert!(
            root["animations"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["name"] == "walk")
        );
        assert!(root["images"].is_array());
        // Every accessor fits in the buffer.
        for a in root["accessors"].as_array().unwrap() {
            let v = &root["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            let end = v["byteOffset"].as_u64().unwrap() + v["byteLength"].as_u64().unwrap();
            assert!(end as usize <= data.len());
        }
        let glb = to_glb(&p);
        assert_eq!(&glb[0..4], b"glTF");
        assert_eq!(
            u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize,
            glb.len()
        );
    }

    #[test]
    fn exports_java_item() {
        let (p, _, _) = crate::minecraft::build(
            &json!({"name": "Sword", "template": "item", "build": "sword"}),
        )
        .unwrap();
        let text = to_gltf(&p);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert!(!v["meshes"].as_array().unwrap().is_empty());
    }
}
