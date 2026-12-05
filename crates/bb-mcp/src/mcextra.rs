//! More ways into Minecraft: GeckoLib (animated mobs *and* items on Java
//! with Fabric/Forge/NeoForge mods), animated textures (`.png.mcmeta`
//! flipbooks for glowing ores, shimmering blades, flickering lanterns),
//! Bedrock attachables (animated held items) and Java blockstates with
//! several states (door open/closed, crop ages).

use std::io::Cursor;
use std::path::{Path, PathBuf};

use bb_core::Project;
use image::{ImageFormat, Rgba, RgbaImage};
use serde_json::{Value, json};

use crate::packs::{model_id, pretty, texture_png, uuid, write, zip_dir};

type Res<T> = Result<T, String>;

fn spec_of(project: &Project) -> Option<&Value> {
    project.extra.get("blockrust_spec")
}

pub fn kind_of(project: &Project) -> String {
    let spec = spec_of(project);
    if let Some(k) = spec.and_then(|s| s.get("kind")).and_then(Value::as_str) {
        return match k {
            "item" | "tool" | "weapon" => "item",
            "block" => "block",
            _ => "entity",
        }
        .into();
    }
    if spec.and_then(|s| s.get("template")).and_then(Value::as_str) == Some("block") {
        return "block".into();
    }
    if project.meta.model_format == "java_block" {
        "item".into()
    } else {
        "entity".into()
    }
}

fn pascal(id: &str) -> String {
    id.split(['_', '-', ' '])
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect()
}

// ------------------------------------------------------------ textures --

fn hsv_rotate(p: Rgba<u8>, deg: f32) -> Rgba<u8> {
    let [r, g, b, a] = p.0;
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    h = (h + deg).rem_euclid(360.0);
    let c = max * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = max - c;
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Rgba([
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
        a,
    ])
}

fn brighten(p: Rgba<u8>, k: f32) -> Rgba<u8> {
    let [r, g, b, a] = p.0;
    let f = |v: u8| {
        if k >= 0.0 {
            (v as f32 + (255.0 - v as f32) * k).round() as u8
        } else {
            (v as f32 * (1.0 + k)).round() as u8
        }
    };
    Rgba([f(r), f(g), f(b), a])
}

fn is_bright(p: Rgba<u8>) -> bool {
    let [r, g, b, a] = p.0;
    if a < 16 {
        return false;
    }
    let max = r.max(g).max(b) as f32;
    let min = r.min(g).min(b) as f32;
    let sat = if max == 0.0 { 0.0 } else { (max - min) / max };
    max > 170.0 && (sat > 0.35 || max > 225.0)
}

pub const TEXTURE_EFFECTS: &[&str] = &["glow", "pulse", "shimmer", "hue", "flicker"];

/// Builds a flipbook: frames stacked vertically plus the `.mcmeta` JSON.
/// `cfg`: `{"effect": "glow|pulse|shimmer|hue|flicker", "frames": 8,
/// "frametime": 2, "interpolate": bool, "only": "bright|all"}`.
pub fn animate_texture(png: &[u8], cfg: &Value) -> Res<(Vec<u8>, Value)> {
    let base = image::load_from_memory(png)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let effect = cfg.get("effect").and_then(Value::as_str).unwrap_or("glow");
    if !TEXTURE_EFFECTS.contains(&effect) {
        return Err(format!(
            "texture_animation: unknown effect \"{effect}\" (use one of: {})",
            TEXTURE_EFFECTS.join(", ")
        ));
    }
    let n = cfg
        .get("frames")
        .and_then(Value::as_u64)
        .unwrap_or(if effect == "shimmer" { 12 } else { 8 })
        .clamp(2, 32) as u32;
    let frametime = cfg
        .get("frametime")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .max(1);
    let interpolate = cfg
        .get("interpolate")
        .and_then(Value::as_bool)
        .unwrap_or(matches!(effect, "glow" | "pulse" | "hue"));
    let only_bright = cfg
        .get("only")
        .and_then(Value::as_str)
        .map_or(effect == "glow", |o| o == "bright");
    let strength = cfg.get("strength").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    let (w, h) = base.dimensions();
    let mut out = RgbaImage::new(w, h * n);
    let mut seed: u64 = 0x9e37_79b9;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let wave = (t * std::f32::consts::TAU).sin();
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let flick = ((seed >> 33) as f32 / (1u64 << 31) as f32) * 2.0 - 1.0;
        for y in 0..h {
            for x in 0..w {
                let p = *base.get_pixel(x, y);
                let q = if p.0[3] < 16 || (only_bright && !is_bright(p)) {
                    p
                } else {
                    match effect {
                        "glow" => brighten(p, (0.12 + 0.22 * wave) * strength),
                        "pulse" => brighten(p, 0.14 * wave * strength),
                        "hue" => hsv_rotate(p, 360.0 * t),
                        "flicker" => brighten(p, 0.12 * flick * strength),
                        _ => {
                            // A diagonal glint sweeping across (perpendicular to
                            // the usual bottom-left → top-right blade).
                            let pos = t * (w + h) as f32 * 1.4 - h as f32 * 0.2;
                            let d = ((x + h - y) as f32 - pos).abs();
                            if d < 1.0 {
                                brighten(p, 0.6 * strength)
                            } else if d < 2.5 {
                                brighten(p, 0.25 * strength)
                            } else {
                                p
                            }
                        }
                    }
                };
                out.put_pixel(x, y + i * h, q);
            }
        }
    }
    let mut bytes = Vec::new();
    out.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    let mut anim = json!({"frametime": frametime, "interpolate": interpolate});
    if w != h {
        anim["width"] = json!(w);
        anim["height"] = json!(h);
    }
    Ok((bytes, json!({"animation": anim})))
}

/// The texture of a model, animated when its spec has `texture_animation`.
pub fn texture_files(project: &Project) -> Res<Option<(Vec<u8>, Option<Value>)>> {
    let Some(png) = texture_png(project) else {
        return Ok(None);
    };
    match spec_of(project).and_then(|s| s.get("texture_animation")) {
        Some(cfg) if !cfg.is_null() => {
            let (png, meta) = animate_texture(&png, cfg)?;
            Ok(Some((png, Some(meta))))
        }
        _ => Ok(Some((png, None))),
    }
}

// ------------------------------------------------------------ geckolib --

/// A copy of a Java block/item model moved to Bedrock-style coordinates
/// (centered on x/z) so it can be written as Bedrock geometry.
fn centered(project: &Project) -> Project {
    let mut p = project.clone();
    if project.meta.model_format == "java_block" || kind_of(project) != "entity" {
        for e in &mut p.elements {
            if let bb_core::Element::Cube(c) = e {
                for v in [&mut c.from, &mut c.to, &mut c.origin] {
                    v[0] -= 8.0;
                    v[2] -= 8.0;
                }
            }
        }
        for g in &mut p.groups {
            g.origin[0] -= 8.0;
            g.origin[2] -= 8.0;
        }
        p.meta.model_format = "bedrock".into();
    }
    p
}

/// GeckoLib assets (geo, animations, texture [+ .mcmeta], item display
/// model) under `assets/<ns>/`, plus ready-to-adapt Java classes in `java/`.
pub fn geckolib(project: &Project, dir: &Path, ns: &str) -> Res<Vec<PathBuf>> {
    if project.elements.iter().any(|e| e.as_mesh().is_some()) {
        return Err("GeckoLib geometry only has boxes: this model uses meshes".into());
    }
    let id = model_id(project);
    let kind = kind_of(project);
    let sub = if kind == "item" || kind == "block" {
        "item"
    } else {
        "entity"
    };
    let p = centered(project);
    let mut written = Vec::new();
    let assets = dir.join("assets").join(ns);
    let mut geo: Value =
        serde_json::from_str(&bb_formats::bedrock::compile(&p)).map_err(|e| e.to_string())?;
    if let Some(d) = geo.pointer_mut("/minecraft:geometry/0/description") {
        d["identifier"] = json!(format!("geometry.{id}"));
    }
    write(
        &assets.join("geo").join(sub).join(format!("{id}.geo.json")),
        &pretty(&geo),
        &mut written,
    )?;
    let has_anims = !project.animations.is_empty();
    if has_anims {
        write(
            &assets
                .join("animations")
                .join(sub)
                .join(format!("{id}.animation.json")),
            bb_anim::bedrock::compile(project).as_bytes(),
            &mut written,
        )?;
    }
    if let Some((png, meta)) = texture_files(project)? {
        let tex = assets.join("textures").join(sub).join(format!("{id}.png"));
        write(&tex, &png, &mut written)?;
        if let Some(m) = meta {
            write(&tex.with_extension("png.mcmeta"), &pretty(&m), &mut written)?;
        }
    }
    if sub == "item" {
        // Display transforms come from the Java model; GeckoLib renders it.
        let java: Value = serde_json::from_str(&bb_formats::java_block::compile(project))
            .unwrap_or_else(|_| json!({}));
        let mut m = json!({"parent": "builtin/entity"});
        if let Some(d) = java.get("display") {
            m["display"] = d.clone();
        }
        write(
            &assets
                .join("models")
                .join("item")
                .join(format!("{id}.json")),
            &pretty(&m),
            &mut written,
        )?;
    }
    // Java classes (GeckoLib 4.x, Minecraft 1.20.5-1.21.x; adjust packages).
    let class = pascal(&id);
    let anim_names: Vec<String> = project.animations.iter().map(|a| a.name.clone()).collect();
    let find = |k: &str| anim_names.iter().find(|n| n.ends_with(k)).cloned();
    let consts: String = anim_names
        .iter()
        .map(|n| {
            let short = n.rsplit('.').next().unwrap_or(n).to_ascii_uppercase();
            format!("    protected static final RawAnimation {short} = RawAnimation.begin().thenLoop(\"{n}\");\n")
        })
        .collect();
    let java_dir = dir.join("java");
    if sub == "entity" {
        let walk =
            find(".walk").map(|n| n.rsplit('.').next().unwrap_or("walk").to_ascii_uppercase());
        let idle =
            find(".idle").map(|n| n.rsplit('.').next().unwrap_or("idle").to_ascii_uppercase());
        let pick = match (walk, idle) {
            (Some(w), Some(i)) => format!("state.setAndContinue(state.isMoving() ? {w} : {i})"),
            (Some(w), None) => {
                format!("state.isMoving() ? state.setAndContinue({w}) : PlayState.STOP")
            }
            (None, Some(i)) => format!("state.setAndContinue({i})"),
            _ => "PlayState.STOP".into(),
        };
        let files = [
            (
                format!("{class}Model.java"),
                format!(
                    "package com.example.{ns}.client;\n\nimport net.minecraft.resources.ResourceLocation;\nimport software.bernie.geckolib.model.DefaultedEntityGeoModel;\nimport com.example.{ns}.entity.{class}Entity;\n\n/** Loads geo/entity/{id}.geo.json, animations/entity/{id}.animation.json and textures/entity/{id}.png. `true`: the \"head\" bone follows where the mob looks. */\npublic class {class}Model extends DefaultedEntityGeoModel<{class}Entity> {{\n    public {class}Model() {{\n        super(ResourceLocation.fromNamespaceAndPath(\"{ns}\", \"{id}\"), true);\n    }}\n}}\n"
                ),
            ),
            (
                format!("{class}Renderer.java"),
                format!(
                    "package com.example.{ns}.client;\n\nimport net.minecraft.client.renderer.entity.EntityRendererProvider;\nimport software.bernie.geckolib.renderer.GeoEntityRenderer;\nimport com.example.{ns}.entity.{class}Entity;\n\npublic class {class}Renderer extends GeoEntityRenderer<{class}Entity> {{\n    public {class}Renderer(EntityRendererProvider.Context context) {{\n        super(context, new {class}Model());\n    }}\n}}\n"
                ),
            ),
            (
                format!("{class}Entity.java"),
                format!(
                    "package com.example.{ns}.entity;\n\nimport net.minecraft.world.entity.EntityType;\nimport net.minecraft.world.entity.PathfinderMob;\nimport net.minecraft.world.entity.ai.goal.*;\nimport net.minecraft.world.entity.player.Player;\nimport net.minecraft.world.level.Level;\nimport software.bernie.geckolib.animatable.GeoEntity;\nimport software.bernie.geckolib.animatable.instance.AnimatableInstanceCache;\nimport software.bernie.geckolib.animation.*;\nimport software.bernie.geckolib.util.GeckoLibUtil;\n\npublic class {class}Entity extends PathfinderMob implements GeoEntity {{\n{consts}    private final AnimatableInstanceCache cache = GeckoLibUtil.createInstanceCache(this);\n\n    public {class}Entity(EntityType<? extends PathfinderMob> type, Level level) {{\n        super(type, level);\n    }}\n\n    @Override\n    protected void registerGoals() {{\n        this.goalSelector.addGoal(0, new FloatGoal(this));\n        this.goalSelector.addGoal(5, new WaterAvoidingRandomStrollGoal(this, 1.0));\n        this.goalSelector.addGoal(6, new LookAtPlayerGoal(this, Player.class, 6.0F));\n        this.goalSelector.addGoal(7, new RandomLookAroundGoal(this));\n    }}\n\n    @Override\n    public void registerControllers(AnimatableManager.ControllerRegistrar controllers) {{\n        controllers.add(new AnimationController<>(this, \"movement\", 5, state -> {pick}));\n    }}\n\n    @Override\n    public AnimatableInstanceCache getAnimatableInstanceCache() {{\n        return cache;\n    }}\n}}\n"
                ),
            ),
        ];
        for (name, text) in files {
            write(&java_dir.join(name), text.as_bytes(), &mut written)?;
        }
    } else {
        let idle = find(".idle")
            .or_else(|| anim_names.first().cloned())
            .map(|n| n.rsplit('.').next().unwrap_or("idle").to_ascii_uppercase());
        let pick = idle.map_or("PlayState.STOP".into(), |i| {
            format!("state.setAndContinue({i})")
        });
        let files = [
            (
                format!("{class}ItemModel.java"),
                format!(
                    "package com.example.{ns}.client;\n\nimport net.minecraft.resources.ResourceLocation;\nimport software.bernie.geckolib.model.DefaultedItemGeoModel;\nimport com.example.{ns}.item.{class}Item;\n\npublic class {class}ItemModel extends DefaultedItemGeoModel<{class}Item> {{\n    public {class}ItemModel() {{\n        super(ResourceLocation.fromNamespaceAndPath(\"{ns}\", \"{id}\"));\n    }}\n}}\n"
                ),
            ),
            (
                format!("{class}ItemRenderer.java"),
                format!(
                    "package com.example.{ns}.client;\n\nimport software.bernie.geckolib.renderer.GeoItemRenderer;\nimport com.example.{ns}.item.{class}Item;\n\npublic class {class}ItemRenderer extends GeoItemRenderer<{class}Item> {{\n    public {class}ItemRenderer() {{\n        super(new {class}ItemModel());\n    }}\n}}\n"
                ),
            ),
            (
                format!("{class}Item.java"),
                format!(
                    "package com.example.{ns}.item;\n\nimport java.util.function.Consumer;\nimport net.minecraft.client.renderer.BlockEntityWithoutLevelRenderer;\nimport net.minecraft.world.item.Item;\nimport software.bernie.geckolib.animatable.GeoItem;\nimport software.bernie.geckolib.animatable.client.GeoRenderProvider;\nimport software.bernie.geckolib.animatable.instance.AnimatableInstanceCache;\nimport software.bernie.geckolib.animation.*;\nimport software.bernie.geckolib.util.GeckoLibUtil;\nimport com.example.{ns}.client.{class}ItemRenderer;\n\n/** An item whose model animates in the hand and inventory (GeckoLib). */\npublic class {class}Item extends Item implements GeoItem {{\n{consts}    private final AnimatableInstanceCache cache = GeckoLibUtil.createInstanceCache(this);\n\n    public {class}Item(Properties properties) {{\n        super(properties);\n    }}\n\n    @Override\n    public void createGeoRenderer(Consumer<GeoRenderProvider> consumer) {{\n        consumer.accept(new GeoRenderProvider() {{\n            private {class}ItemRenderer renderer;\n\n            @Override\n            public BlockEntityWithoutLevelRenderer getGeoItemRenderer() {{\n                if (this.renderer == null) this.renderer = new {class}ItemRenderer();\n                return this.renderer;\n            }}\n        }});\n    }}\n\n    @Override\n    public void registerControllers(AnimatableManager.ControllerRegistrar controllers) {{\n        controllers.add(new AnimationController<>(this, \"main\", 0, state -> {pick}));\n    }}\n\n    @Override\n    public AnimatableInstanceCache getAnimatableInstanceCache() {{\n        return cache;\n    }}\n}}\n"
                ),
            ),
        ];
        for (name, text) in files {
            write(&java_dir.join(name), text.as_bytes(), &mut written)?;
        }
    }
    let readme = format!(
        "# {name} (GeckoLib)\n\nCopie a pasta `assets/{ns}` para `src/main/resources/assets/{ns}` do seu mod (Fabric, Forge ou NeoForge) com o GeckoLib 4 instalado.\n\nAs classes em `java/` sao um ponto de partida para o GeckoLib 4.x (Minecraft 1.20.5 a 1.21.x): ajuste o pacote, registre {what} e o renderer como de costume.\n\nAnimacoes: {anims}\n",
        name = project.name,
        what = if sub == "entity" {
            format!("a entidade `{class}Entity` (atributos com `Mob.createMobAttributes()`)")
        } else {
            format!("o item `{class}Item`")
        },
        anims = if anim_names.is_empty() {
            "nenhuma".into()
        } else {
            anim_names.join(", ")
        },
    );
    write(&dir.join("LEIA-ME.md"), readme.as_bytes(), &mut written)?;
    Ok(written)
}

// ------------------------------------------------------- attachables --

/// Bedrock geometry of an item with a `holder` root bone bound to the hand,
/// for attachables.
fn attachable_geometry(project: &Project, id: &str) -> Res<Value> {
    let p = centered(project);
    let mut geo: Value =
        serde_json::from_str(&bb_formats::bedrock::compile(&p)).map_err(|e| e.to_string())?;
    let desc = geo
        .pointer_mut("/minecraft:geometry/0")
        .ok_or("bad geometry")?;
    desc["description"]["identifier"] = json!(format!("geometry.{id}"));
    if let Some(Value::Array(bones)) = desc.get_mut("bones") {
        for b in bones.iter_mut() {
            if b.get("parent").is_none() {
                b["parent"] = json!("holder");
            }
        }
        bones.insert(
            0,
            json!({"name": "holder", "pivot": [0, 8, 0], "binding": "q.item_slot_to_bone_name(context.item_slot)"}),
        );
    }
    Ok(geo)
}

/// Writes an attachable item (held model, hold poses, item, icon) into an
/// add-on's resource (`rp`) and behaviour (`bp`) packs.
pub fn bedrock_attachable(
    project: &Project,
    rp: &Path,
    bp: &Path,
    ns: &str,
    written: &mut Vec<PathBuf>,
) -> Res<()> {
    let id = model_id(project);
    let full = format!("{ns}:{id}");
    write(
        &rp.join("models")
            .join("entity")
            .join(format!("{id}.geo.json")),
        &pretty(&attachable_geometry(project, &id)?),
        written,
    )?;
    if let Some(png) = texture_png(project) {
        write(
            &rp.join("textures").join("entity").join(format!("{id}.png")),
            &png,
            written,
        )?;
        write(
            &rp.join("textures").join("items").join(format!("{id}.png")),
            &png,
            written,
        )?;
    }
    // Hold poses (first and third person) plus the model's own animations.
    let mut anims = serde_json::Map::new();
    let hold_first = format!("animation.{id}.hold_first_person");
    let hold_third = format!("animation.{id}.hold_third_person");
    anims.insert(hold_first.clone(), json!({"loop": true, "bones": {"holder": {"rotation": [-15, 50, 10], "position": [-2, 6, 4], "scale": 0.9}}}));
    anims.insert(hold_third.clone(), json!({"loop": true, "bones": {"holder": {"rotation": [-80, 0, 0], "position": [0, -10, -4], "scale": 0.85}}}));
    let mut short_names = serde_json::Map::new();
    short_names.insert("hold_first_person".into(), json!(hold_first));
    short_names.insert("hold_third_person".into(), json!(hold_third));
    let mut animate = vec![
        json!({"hold_first_person": "context.is_first_person == 1.0"}),
        json!({"hold_third_person": "context.is_first_person == 0.0"}),
    ];
    if !project.animations.is_empty() {
        let own: Value =
            serde_json::from_str(&bb_anim::bedrock::compile(project)).map_err(|e| e.to_string())?;
        if let Some(Value::Object(m)) = own.get("animations") {
            for (k, v) in m {
                anims.insert(k.clone(), v.clone());
                let short = k.rsplit('.').next().unwrap_or(k).to_owned();
                short_names.insert(short.clone(), json!(k));
                animate.push(json!(short));
            }
        }
    }
    write(
        &rp.join("animations").join(format!("{id}.animation.json")),
        &pretty(&json!({"format_version": "1.8.0", "animations": anims})),
        written,
    )?;
    write(
        &rp.join("attachables").join(format!("{id}.json")),
        &pretty(&json!({
            "format_version": "1.10.0",
            "minecraft:attachable": {"description": {
                "identifier": full,
                "materials": {"default": "entity_alphatest", "enchanted": "entity_alphatest_glint"},
                "textures": {"default": format!("textures/entity/{id}"), "enchanted": "textures/misc/enchanted_item_glint"},
                "geometry": {"default": format!("geometry.{id}")},
                "animations": short_names,
                "scripts": {"animate": animate},
                "render_controllers": ["controller.render.item_default"]
            }}
        })),
        written,
    )?;
    write(
        &rp.join("textures").join("item_texture.json"),
        &pretty(
            &json!({"resource_pack_name": id, "texture_name": "atlas.items", "texture_data": {id.clone(): {"textures": format!("textures/items/{id}")}}}),
        ),
        written,
    )?;
    write(
        &bp.join("items").join(format!("{id}.json")),
        &pretty(&json!({
            "format_version": "1.20.50",
            "minecraft:item": {
                "description": {"identifier": full, "menu_category": {"category": "equipment"}},
                "components": {
                    "minecraft:icon": id,
                    "minecraft:display_name": {"value": project.name},
                    "minecraft:max_stack_size": 1,
                    "minecraft:hand_equipped": true,
                    "minecraft:damage": 6
                }
            }
        })),
        written,
    )?;
    Ok(())
}

// ------------------------------------------------------- block states --

/// One Java pack with a block in several states: models
/// `block/<id>_<value>.json`, a blockstate mapping `<property>=<value>` to
/// each, and an item definition showing the first state.
pub fn java_block_states(
    states: &[(String, Project)],
    dir: &Path,
    ns: &str,
    block_id: &str,
    property: &str,
) -> Res<Vec<PathBuf>> {
    if states.is_empty() {
        return Err("no states".into());
    }
    let mut written = Vec::new();
    let assets = dir.join("assets").join(ns);
    let mut variants = serde_json::Map::new();
    for (value, project) in states {
        if project.meta.model_format != "java_block" {
            return Err(format!("state {value}: not a Java block model"));
        }
        let mid = format!("{block_id}_{value}");
        let mut p = project.clone();
        for t in &mut p.textures {
            t.name = format!("{mid}.png");
            t.extra.insert("folder".into(), json!("block"));
            t.extra.insert("namespace".into(), json!(ns));
        }
        write(
            &assets
                .join("models")
                .join("block")
                .join(format!("{mid}.json")),
            bb_formats::java_block::compile(&p).as_bytes(),
            &mut written,
        )?;
        if let Some((png, meta)) = texture_files(project)? {
            let tex = assets
                .join("textures")
                .join("block")
                .join(format!("{mid}.png"));
            write(&tex, &png, &mut written)?;
            if let Some(m) = meta {
                write(&tex.with_extension("png.mcmeta"), &pretty(&m), &mut written)?;
            }
        }
        variants.insert(
            format!("{property}={value}"),
            json!({"model": format!("{ns}:block/{mid}")}),
        );
    }
    write(
        &assets.join("blockstates").join(format!("{block_id}.json")),
        &pretty(&json!({"variants": variants})),
        &mut written,
    )?;
    write(
        &assets.join("items").join(format!("{block_id}.json")),
        &pretty(
            &json!({"model": {"type": "minecraft:model", "model": format!("{ns}:block/{block_id}_{}", states[0].0)}}),
        ),
        &mut written,
    )?;
    let mcmeta = dir.join("pack.mcmeta");
    if !mcmeta.exists() {
        write(
            &mcmeta,
            &pretty(
                &json!({"pack": {"pack_format": 46, "supported_formats": [34, 99], "description": format!("{block_id} - feito com Blockrust")}}),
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
    let _ = uuid;
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_tool_set_and_states() {
        let dir = std::env::temp_dir().join(format!("bb_var_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = crate::tools::Session::new(dir.clone());
        let r = s.call("make_variants", json!({"set": "tools", "material_name": "ruby", "palette": {"main": "#d9203d"}, "export": {"format": "java_resource_pack", "path": "pack", "namespace": "demo"}}).as_object().unwrap());
        assert!(!r.is_error);
        assert!(
            dir.join("pack/assets/demo/models/item/ruby_pickaxe.json")
                .exists()
        );
        // Block states: a crate closed/open.
        s.call("build_model", json!({"spec": {"name": "Box", "template": "block", "build": "crate"}, "preview": false}).as_object().unwrap());
        let r = s.call("make_variants", json!({"variants": [{"state": "closed"}, {"state": "open", "palette": {"main": "#c89a5a"}}], "export": {"path": "states", "property": "open", "block_id": "box"}}).as_object().unwrap());
        assert!(!r.is_error);
        let bs: Value = serde_json::from_slice(
            &std::fs::read(dir.join("states/assets/blockrust/blockstates/box.json")).unwrap(),
        )
        .unwrap();
        assert!(bs["variants"]["open=open"].is_object());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flipbook_has_frames_and_meta() {
        let mut img = RgbaImage::from_pixel(16, 16, Rgba([90, 90, 100, 255]));
        img.put_pixel(4, 4, Rgba([80, 240, 220, 255]));
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        for e in TEXTURE_EFFECTS {
            let (out, meta) = animate_texture(&png, &json!({"effect": e, "frames": 6})).unwrap();
            let o = image::load_from_memory(&out).unwrap();
            assert_eq!((o.width(), o.height()), (16, 96), "{e}");
            assert!(meta["animation"]["frametime"].as_u64().unwrap() >= 1);
        }
    }

    #[test]
    fn geckolib_entity_and_item() {
        let dir = std::env::temp_dir().join(format!("bb_gecko_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mob, _, _) = crate::minecraft::build(
            &json!({"name": "Pig Test", "template": "quadruped", "build": "pig"}),
        )
        .unwrap();
        let files = geckolib(&mob, &dir.join("mob"), "demo").unwrap();
        assert!(
            files
                .iter()
                .any(|f| f.ends_with("geo/entity/pig_test.geo.json"))
        );
        assert!(files.iter().any(|f| f.ends_with("java/PigTestEntity.java")));
        let sword = serde_json::from_str::<Value>(
            crate::tools::EXAMPLES
                .iter()
                .find(|e| e.0 == "mc_ruby_sword")
                .unwrap()
                .1,
        )
        .unwrap();
        let (item, _, _) = crate::minecraft::build(&sword).unwrap();
        let files = geckolib(&item, &dir.join("item"), "demo").unwrap();
        assert!(
            files
                .iter()
                .any(|f| f.ends_with("models/item/ruby_sword.json"))
        );
        let geo: Value = serde_json::from_slice(
            &std::fs::read(
                files
                    .iter()
                    .find(|f| f.to_string_lossy().ends_with(".geo.json"))
                    .unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(geo.pointer("/minecraft:geometry/0/bones/0/cubes").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
