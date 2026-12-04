//! Open → save → open must not lose or change anything.

use bb_core::{FaceDirection, FaceTexture, OutlinerNode};
use bb_formats::Codec;
use bb_formats::bbmodel::{BbModelCodec, compile, parse};
use serde_json::Value;

fn fixture(name: &str) -> String {
    let path = format!("{}/../../tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Removes keys that Blockbench itself moves around and that carry no data.
fn normalise(v: &mut Value) {
    if let Some(groups) = v.get_mut("groups").and_then(Value::as_array_mut) {
        for g in groups {
            if let Some(o) = g.as_object_mut() {
                o.remove("isOpen");
            }
        }
    }
}

fn assert_semantic_roundtrip(name: &str) {
    let text = fixture(name);
    let project = parse(&text).unwrap();
    let saved = compile(&project, false);
    let again = parse(&saved).unwrap();
    assert_eq!(
        project, again,
        "{name}: project changed after save + reopen"
    );

    let mut original: Value = serde_json::from_str(&text).unwrap();
    let mut written: Value = serde_json::from_str(&saved).unwrap();
    normalise(&mut original);
    normalise(&mut written);
    let mut diffs = Vec::new();
    diff("", &original, &written, &mut diffs);
    assert!(
        diffs.is_empty(),
        "{name}: JSON differs after round trip:\n{}",
        diffs.join("\n")
    );
}

fn diff(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    Some(w) => diff(&format!("{path}.{k}"), v, w, out),
                    None => out.push(format!("{path}.{k}: missing after save")),
                }
            }
            for k in y.keys().filter(|k| !x.contains_key(*k)) {
                out.push(format!("{path}.{k}: added by save"));
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), v, w, out);
            }
        }
        _ if a != b => out.push(format!("{path}: {a} -> {b}")),
        _ => {}
    }
}

#[test]
fn java_block_roundtrip_is_lossless() {
    assert_semantic_roundtrip("java_block.bbmodel");
}

#[test]
fn bedrock_roundtrip_is_lossless() {
    assert_semantic_roundtrip("bedrock_entity.bbmodel");
}

#[test]
fn java_block_contents() {
    let p = parse(&fixture("java_block.bbmodel")).unwrap();
    assert_eq!(p.meta.model_format, "java_block");
    assert_eq!(p.elements.len(), 3);
    assert_eq!(p.textures.len(), 2);
    assert_eq!(p.groups.len(), 1);
    let pot = p.elements[0].as_cube().unwrap();
    assert_eq!(pot.name, "pot");
    assert_eq!(pot.from, [5.0, 0.0, 5.0]);
    assert_eq!(
        pot.face(FaceDirection::North).texture,
        FaceTexture::Texture(p.textures[0].uuid)
    );
    assert_eq!(pot.face(FaceDirection::Up).cullface, "up");
    let leaves = p.elements[1].as_cube().unwrap();
    assert!(leaves.rescale);
    assert_eq!(leaves.rotation, [0.0, 45.0, 0.0]);
    assert_eq!(
        leaves.face(FaceDirection::Down).texture,
        FaceTexture::Disabled
    );
    assert_eq!(leaves.face(FaceDirection::North).rotation, 90.0);
    // Unknown project keys are preserved.
    assert_eq!(p.extra["parent"], "block/block");
    assert!(p.extra.contains_key("display"));
}

#[test]
fn bedrock_keeps_unknown_elements_and_animations() {
    let p = parse(&fixture("bedrock_entity.bbmodel")).unwrap();
    assert!(p.is_bone_rig());
    let kinds: Vec<_> = p.elements.iter().map(|e| e.kind().to_owned()).collect();
    assert_eq!(
        kinds,
        ["cube", "cube", "cube", "cube", "cube", "mesh", "locator"]
    );
    let horn = p.elements[5].as_mesh().expect("meshes are parsed");
    assert_eq!(horn.vertices.len(), 3);
    assert_eq!(horn.faces.len(), 1);
    assert_eq!(horn.faces[0].1.uv_of("b"), [1.0, 0.0]);
    assert_eq!(
        horn.faces[0].1.texture,
        FaceTexture::Texture(p.textures[0].uuid)
    );
    assert_eq!(p.animations.len(), 1);
    let anim = &p.animations[0];
    assert_eq!(anim.name, "animation.robot.wave");
    assert_eq!(anim.loop_mode, "loop");
    let arm = p.groups.iter().find(|g| g.name == "rightArm").unwrap();
    let kf = &anim.animator(arm.uuid).unwrap().keyframes[0];
    assert_eq!(kf.channel, "rotation");
    assert_eq!(
        kf.data_points[0].values[2],
        "math.sin(query.anim_time*360)*20"
    );
    // Nested bones.
    let OutlinerNode::Group { children, .. } = &p.outliner[0] else {
        panic!()
    };
    assert_eq!(children.len(), 4);
    let head = p.groups.iter().find(|g| g.name == "head").unwrap();
    assert_eq!(head.rotation, [0.0, 15.0, 0.0]);
    assert_eq!(head.extra["bedrock_binding"], "");
}

#[test]
fn legacy_inline_groups_are_upgraded() {
    let p = parse(&fixture("legacy_4_5.bbmodel")).unwrap();
    assert_eq!(p.meta.format_version, "5.0");
    assert_eq!(p.groups.len(), 1);
    assert_eq!(p.groups[0].name, "root");
    assert_eq!(p.groups[0].rotation, [0.0, 0.0, 10.0]);
    let OutlinerNode::Group { children, .. } = &p.outliner[0] else {
        panic!()
    };
    assert_eq!(children.len(), 1);
    assert_eq!(
        p.textures[0].relative_path.as_deref(),
        Some("../textures/stone.png")
    );

    // Saved in the 5.0 layout: groups array + slim outliner.
    let saved: Value = serde_json::from_str(&compile(&p, false)).unwrap();
    assert_eq!(saved["meta"]["format_version"], "5.0");
    assert_eq!(saved["groups"][0]["name"], "root");
    assert!(saved["outliner"][0].get("name").is_none());
    let again = parse(&compile(&p, true)).unwrap();
    assert_eq!(p, again);
}

#[test]
fn codec_trait_and_errors() {
    let codec = BbModelCodec;
    assert_eq!(codec.extension(), "bbmodel");
    let p = codec
        .import(fixture("java_block.bbmodel").as_bytes())
        .unwrap();
    let bytes = codec.export(&p).unwrap();
    assert_eq!(codec.import(&bytes).unwrap(), p);

    assert!(parse("[]").is_err());
    assert!(parse("{\"elements\": []}").is_err());
    assert!(parse("<lz>abc").is_err());
}

#[test]
fn bbmodel_exports_to_java_and_back() {
    let p = parse(&fixture("java_block.bbmodel")).unwrap();
    let json = bb_formats::java_block::compile(&p);
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["parent"], "block/block");
    assert_eq!(v["elements"].as_array().unwrap().len(), 3);
    // Leaves: 45° on Y with rescale, single-axis syntax.
    let leaves = &v["elements"][1];
    assert_eq!(leaves["rotation"]["axis"], "y");
    assert_eq!(leaves["rotation"]["angle"], 45);
    assert_eq!(leaves["rotation"]["rescale"], true);
    assert!(
        leaves["faces"].get("down").is_none(),
        "disabled faces are not exported"
    );
    assert_eq!(v["textures"].as_object().unwrap().len(), 2);

    let back = bb_formats::java_block::parse(&json, None).unwrap();
    assert_eq!(back.elements.len(), 3);
    for (a, b) in p.elements.iter().zip(&back.elements) {
        let (a, b) = (a.as_cube().unwrap(), b.as_cube().unwrap());
        assert_eq!(a.from, b.from);
        assert_eq!(a.to, b.to);
        assert_eq!(a.rotation, b.rotation);
        assert_eq!(
            a.face(FaceDirection::North).uv,
            b.face(FaceDirection::North).uv
        );
    }
}

#[test]
fn bbmodel_exports_to_bedrock_and_back() {
    let p = parse(&fixture("bedrock_entity.bbmodel")).unwrap();
    let json = bb_formats::bedrock::compile(&p);
    let v: Value = serde_json::from_str(&json).unwrap();
    let geo = &v["minecraft:geometry"][0];
    assert_eq!(geo["description"]["identifier"], "geometry.robot");
    assert_eq!(geo["description"]["texture_width"], 64);
    let bones = geo["bones"].as_array().unwrap();
    let names: Vec<_> = bones.iter().map(|b| b["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["body", "head", "rightArm"]);
    assert_eq!(bones[1]["parent"], "body");
    assert!(bones[2]["locators"].get("hand_item").is_some());

    let back = bb_formats::bedrock::parse(&json).unwrap();
    assert_eq!(back.groups.len(), 3);
    let cubes = |p: &bb_core::Project| {
        p.elements
            .iter()
            .filter_map(|e| e.as_cube().cloned())
            .collect::<Vec<_>>()
    };
    let (a, b) = (cubes(&p), cubes(&back));
    assert_eq!(a.len(), b.len());
    for x in &a {
        // Bedrock files do not store cube names; match by geometry.
        let y = b
            .iter()
            .find(|y| y.from == x.from && y.to == x.to && y.inflate == x.inflate)
            .unwrap_or_else(|| panic!("{} missing after export", x.name));
        assert_eq!(
            (x.from, x.to, x.uv_offset, x.inflate),
            (y.from, y.to, y.uv_offset, y.inflate),
            "{}",
            x.name
        );
    }
}
