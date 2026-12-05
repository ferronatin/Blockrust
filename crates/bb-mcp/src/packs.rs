//! Exports Minecraft-ready packs: a Java resource pack (model, texture,
//! item definition / blockstate) and a Bedrock add-on (resource pack with
//! geometry, texture, animations and client entity, plus a minimal
//! behaviour pack so the entity can be spawned with its spawn egg). Both are
//! written as folders and as zip files (`.zip` / `.mcaddon`).

use std::io::Write;
use std::path::{Path, PathBuf};

use base64::Engine;
use bb_core::Project;
use serde_json::{Value, json};

pub(crate) fn write(path: &Path, bytes: &[u8], written: &mut Vec<PathBuf>) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    written.push(path.to_path_buf());
    Ok(())
}

pub(crate) fn texture_png(project: &Project) -> Option<Vec<u8>> {
    let t = project.textures.first()?;
    let data = t.source.as_deref()?.split_once(";base64,")?.1;
    base64::engine::general_purpose::STANDARD.decode(data).ok()
}

pub(crate) fn model_id(project: &Project) -> String {
    project
        .extra
        .get("model_identifier")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            project
                .name
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect()
        })
}

pub(crate) fn pretty(v: &Value) -> Vec<u8> {
    serde_json::to_string_pretty(v)
        .unwrap_or_default()
        .into_bytes()
}

/// Zips a folder (stored + deflated files, folder-relative paths).
pub(crate) fn zip_dir(
    dir: &Path,
    out: &Path,
    prefix: &str,
    zip: &mut zip::ZipWriter<std::fs::File>,
) -> Result<(), String> {
    let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(|e| e.path());
        for e in entries {
            let p = e.path();
            if p == out {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else {
                let rel = p.strip_prefix(dir).map_err(|e| e.to_string())?;
                let name = format!("{prefix}{}", rel.to_string_lossy().replace('\\', "/"));
                zip.start_file(name, opts).map_err(|e| e.to_string())?;
                zip.write_all(&std::fs::read(&p).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    Ok(())
}

/// Java Edition resource pack at `dir`: `assets/<ns>/models/<item|block>/<id>.json`,
/// the texture, an item definition (1.21.4+) or blockstate, `pack.mcmeta`,
/// and `<dir>.zip`.
pub fn java_resource_pack(
    project: &Project,
    dir: &Path,
    namespace: &str,
) -> Result<Vec<PathBuf>, String> {
    if project.meta.model_format != "java_block" {
        return Err("this model is not a Java block/item model; build it with \"kind\": \"block\" or \"item\" (edition java)".into());
    }
    let id = model_id(project);
    let folder = project
        .textures
        .first()
        .and_then(|t| t.extra.get("folder"))
        .and_then(Value::as_str)
        .unwrap_or("item")
        .to_owned();
    let mut p = project.clone();
    for t in &mut p.textures {
        t.name = format!("{id}.png");
        t.extra.insert("folder".into(), json!(folder));
        t.extra.insert("namespace".into(), json!(namespace));
    }
    let mut written = Vec::new();
    let assets = dir.join("assets").join(namespace);
    write(
        &assets
            .join("models")
            .join(&folder)
            .join(format!("{id}.json")),
        bb_formats::java_block::compile(&p).as_bytes(),
        &mut written,
    )?;
    if let Some((png, meta)) = crate::mcextra::texture_files(project)? {
        let tex = assets
            .join("textures")
            .join(&folder)
            .join(format!("{id}.png"));
        write(&tex, &png, &mut written)?;
        if let Some(m) = meta {
            write(&tex.with_extension("png.mcmeta"), &pretty(&m), &mut written)?;
        }
    }
    let model_ref = format!("{namespace}:{folder}/{id}");
    if folder == "block" {
        write(
            &assets.join("blockstates").join(format!("{id}.json")),
            &pretty(&json!({"variants": {"": {"model": model_ref}}})),
            &mut written,
        )?;
    }
    write(
        &assets.join("items").join(format!("{id}.json")),
        &pretty(&json!({"model": {"type": "minecraft:model", "model": model_ref}})),
        &mut written,
    )?;
    let mcmeta = dir.join("pack.mcmeta");
    if !mcmeta.exists() {
        write(
            &mcmeta,
            &pretty(
                &json!({"pack": {"pack_format": 46, "supported_formats": [34, 99], "description": format!("{} - feito com Blockrust", project.name)}}),
            ),
            &mut written,
        )?;
    }
    let zip_path = dir.with_extension("zip");
    let file = std::fs::File::create(&zip_path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    zip_dir(dir, &zip_path, "", &mut zip)?;
    zip.finish().map_err(|e| e.to_string())?;
    written.push(zip_path);
    Ok(written)
}

pub(crate) fn uuid() -> String {
    bb_core::new_uuid().to_string()
}

/// Bedrock add-on at `dir`: `<id>_RP` (manifest, geometry, texture,
/// animations, client entity) and `<id>_BP` (manifest, server entity with a
/// spawn egg and simple wandering AI), plus `<dir>.mcaddon`.
pub fn bedrock_addon(
    project: &Project,
    dir: &Path,
    namespace: &str,
) -> Result<Vec<PathBuf>, String> {
    let is_item = crate::mcextra::kind_of(project) == "item";
    if !is_item
        && !matches!(
            project.meta.model_format.as_str(),
            "bedrock" | "bedrock_block"
        )
    {
        return Err("this model is not a Bedrock model; build it with \"kind\": \"entity\" (or edition bedrock)".into());
    }
    let id = model_id(project);
    let full = format!("{namespace}:{id}");
    let mut written = Vec::new();
    let rp = dir.join(format!("{id}_RP"));
    let bp = dir.join(format!("{id}_BP"));
    let rp_uuid = uuid();
    let rp_header = json!({"name": format!("{} RP", project.name), "description": "Feito com Blockrust", "uuid": rp_uuid, "version": [1, 0, 0], "min_engine_version": [1, 20, 0]});
    write(
        &rp.join("manifest.json"),
        &pretty(
            &json!({"format_version": 2, "header": rp_header, "modules": [{"type": "resources", "uuid": uuid(), "version": [1, 0, 0]}]}),
        ),
        &mut written,
    )?;
    if is_item {
        // Held items become attachables: the model shows in the hand and can animate.
        let bp_header = json!({"name": format!("{} BP", project.name), "description": "Feito com Blockrust", "uuid": uuid(), "version": [1, 0, 0], "min_engine_version": [1, 20, 50]});
        write(
            &bp.join("manifest.json"),
            &pretty(
                &json!({"format_version": 2, "header": bp_header, "modules": [{"type": "data", "uuid": uuid(), "version": [1, 0, 0]}], "dependencies": [{"uuid": rp_uuid, "version": [1, 0, 0]}]}),
            ),
            &mut written,
        )?;
        crate::mcextra::bedrock_attachable(project, &rp, &bp, namespace, &mut written)?;
        for lang in ["en_US", "pt_BR"] {
            write(
                &rp.join("texts").join(format!("{lang}.lang")),
                format!("item.{full}={}\n", project.name).as_bytes(),
                &mut written,
            )?;
        }
        let addon = dir.with_extension("mcaddon");
        let file = std::fs::File::create(&addon).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(file);
        zip_dir(&rp, &addon, &format!("{id}_RP/"), &mut zip)?;
        zip_dir(&bp, &addon, &format!("{id}_BP/"), &mut zip)?;
        zip.finish().map_err(|e| e.to_string())?;
        written.push(addon);
        return Ok(written);
    }
    let geo_text = bb_formats::bedrock::compile(project);
    let geo: Value = serde_json::from_str(&geo_text).map_err(|e| e.to_string())?;
    let geometry = geo
        .pointer("/minecraft:geometry/0/description/identifier")
        .and_then(Value::as_str)
        .unwrap_or("geometry.unknown")
        .to_owned();
    write(
        &rp.join("models")
            .join("entity")
            .join(format!("{id}.geo.json")),
        geo_text.as_bytes(),
        &mut written,
    )?;
    if let Some(png) = texture_png(project) {
        write(
            &rp.join("textures").join("entity").join(format!("{id}.png")),
            &png,
            &mut written,
        )?;
    }
    let mut animations = serde_json::Map::new();
    let mut animate: Vec<Value> = Vec::new();
    if !project.animations.is_empty() {
        write(
            &rp.join("animations").join(format!("{id}.animation.json")),
            bb_anim::bedrock::compile(project).as_bytes(),
            &mut written,
        )?;
        for a in &project.animations {
            let short = a.name.rsplit('.').next().unwrap_or(&a.name).to_owned();
            animations.insert(short.clone(), json!(a.name));
            match short.as_str() {
                "walk" | "move" => animate.push(json!({short: "query.modified_move_speed > 0.05"})),
                "idle" => animate.push(json!({short: "query.modified_move_speed < 0.05"})),
                "attack" => animate.push(json!({short: "variable.attack_time > 0"})),
                _ => {}
            }
        }
    }
    let mut description = json!({
        "identifier": full,
        "materials": {"default": "entity_alphatest"},
        "textures": {"default": format!("textures/entity/{id}")},
        "geometry": {"default": geometry},
        "render_controllers": ["controller.render.default"],
        "spawn_egg": {"base_color": "#6b8f3a", "overlay_color": "#2b2230"}
    });
    if !animations.is_empty() {
        description["animations"] = Value::Object(animations);
        description["scripts"] = json!({"animate": animate});
    }
    write(
        &rp.join("entity").join(format!("{id}.entity.json")),
        &pretty(
            &json!({"format_version": "1.10.0", "minecraft:client_entity": {"description": description}}),
        ),
        &mut written,
    )?;
    write(
        &rp.join("texts").join("en_US.lang"),
        format!(
            "entity.{full}.name={}\nitem.spawn_egg.entity.{full}.name=Spawn {}\n",
            project.name, project.name
        )
        .as_bytes(),
        &mut written,
    )?;
    write(
        &rp.join("texts").join("pt_BR.lang"),
        format!(
            "entity.{full}.name={}\nitem.spawn_egg.entity.{full}.name=Gerar {}\n",
            project.name, project.name
        )
        .as_bytes(),
        &mut written,
    )?;
    // Behaviour pack: a gentle wandering mob.
    let (w, h) = project
        .bounds()
        .map(|(a, b)| {
            (
                ((b[0] - a[0]).max(b[2] - a[2]) / 16.0).clamp(0.3, 4.0),
                ((b[1] - a[1]) / 16.0).clamp(0.3, 4.0),
            )
        })
        .unwrap_or((0.8, 0.9));
    write(
        &bp.join("manifest.json"),
        &pretty(&json!({
            "format_version": 2,
            "header": {"name": format!("{} BP", project.name), "description": "Feito com Blockrust", "uuid": uuid(), "version": [1, 0, 0], "min_engine_version": [1, 20, 0]},
            "modules": [{"type": "data", "uuid": uuid(), "version": [1, 0, 0]}],
            "dependencies": [{"uuid": rp_uuid, "version": [1, 0, 0]}]
        })),
        &mut written,
    )?;
    write(
        &bp.join("entities").join(format!("{id}.json")),
        &pretty(&json!({
            "format_version": "1.20.0",
            "minecraft:entity": {
                "description": {"identifier": full, "is_spawnable": true, "is_summonable": true, "is_experimental": false},
                "components": {
                    "minecraft:type_family": {"family": ["mob", id]},
                    "minecraft:collision_box": {"width": (w * 100.0).round() / 100.0, "height": (h * 100.0).round() / 100.0},
                    "minecraft:health": {"value": 10, "max": 10},
                    "minecraft:physics": {},
                    "minecraft:pushable": {"is_pushable": true, "is_pushable_by_piston": true},
                    "minecraft:movement": {"value": 0.2},
                    "minecraft:movement.basic": {},
                    "minecraft:navigation.walk": {"can_walk": true, "avoid_water": true},
                    "minecraft:jump.static": {},
                    "minecraft:behavior.float": {"priority": 0},
                    "minecraft:behavior.random_stroll": {"priority": 6, "speed_multiplier": 1.0},
                    "minecraft:behavior.look_at_player": {"priority": 7, "look_distance": 6.0},
                    "minecraft:behavior.random_look_around": {"priority": 8}
                }
            }
        })),
        &mut written,
    )?;
    let addon = dir.with_extension("mcaddon");
    let file = std::fs::File::create(&addon).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipWriter::new(file);
    zip_dir(&rp, &addon, &format!("{id}_RP/"), &mut zip)?;
    zip_dir(&bp, &addon, &format!("{id}_BP/"), &mut zip)?;
    zip.finish().map_err(|e| e.to_string())?;
    written.push(addon);
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_are_written() {
        let dir = std::env::temp_dir().join(format!("blockrust_packs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sword: Value = serde_json::from_str(include_str!(
            "../../../skills/blockrust-lowpoly/assets/minecraft/ruby_sword.json"
        ))
        .unwrap();
        let (p, _, _) = crate::spec::build(&sword).unwrap();
        let files = java_resource_pack(&p, &dir.join("ruby_pack"), "blockrust").unwrap();
        assert!(
            files
                .iter()
                .any(|f| f.ends_with("assets/blockrust/models/item/ruby_sword.json"))
        );
        let model = std::fs::read_to_string(
            dir.join("ruby_pack/assets/blockrust/models/item/ruby_sword.json"),
        )
        .unwrap();
        assert!(model.contains("blockrust:item/ruby_sword"), "{model}");
        assert!(dir.join("ruby_pack.zip").exists());

        let capy: Value = serde_json::from_str(include_str!(
            "../../../skills/blockrust-lowpoly/assets/minecraft/capybara.json"
        ))
        .unwrap();
        let (p, _, _) = crate::spec::build(&capy).unwrap();
        bedrock_addon(&p, &dir.join("capy"), "blockrust").unwrap();
        let entity =
            std::fs::read_to_string(dir.join("capy/capybara_RP/entity/capybara.entity.json"))
                .unwrap();
        assert!(entity.contains("geometry.capybara") && entity.contains("animation.capybara.walk"));
        assert!(dir.join("capy.mcaddon").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
