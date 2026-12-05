//! MCP tools: build, edit, preview, save and export low-poly models.
//!
//! The session keeps one model. Its source of truth is the spec (see
//! `spec.rs`), so every edit rebuilds the model and returns a fresh preview
//! the agent can look at before the next step.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use base64::Engine;
use bb_core::Project;
use bb_render::headless::Renderer;
use bb_render::{OrbitCamera, SceneOptions};
use serde_json::{Map, Value, json};

use crate::palette::Palette;
use crate::spec;

pub const GUIDE: &str =
    include_str!("../../../skills/blockrust-lowpoly/references/design-guide.md");
pub const SPEC_REFERENCE: &str =
    include_str!("../../../skills/blockrust-lowpoly/references/spec.md");
pub const MINECRAFT_GUIDE: &str =
    include_str!("../../../skills/blockrust-lowpoly/references/minecraft.md");

/// Built-in example specs (also shipped in the skill's assets).
pub const EXAMPLES: &[(&str, &str)] = &[
    (
        "fox",
        include_str!("../../../skills/blockrust-lowpoly/assets/examples/fox.json"),
    ),
    (
        "penguin",
        include_str!("../../../skills/blockrust-lowpoly/assets/examples/penguin.json"),
    ),
    (
        "pine_tree",
        include_str!("../../../skills/blockrust-lowpoly/assets/examples/pine_tree.json"),
    ),
    (
        "mushroom_house",
        include_str!("../../../skills/blockrust-lowpoly/assets/examples/mushroom_house.json"),
    ),
    (
        "crystal",
        include_str!("../../../skills/blockrust-lowpoly/assets/examples/crystal.json"),
    ),
    (
        "mc_amethyst_ore",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/amethyst_ore.json"),
    ),
    (
        "mc_glow_moth",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/glow_moth.json"),
    ),
    (
        "mc_ruby_sword",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/ruby_sword.json"),
    ),
    (
        "mc_war_hammer",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/war_hammer.json"),
    ),
    (
        "mc_lantern_block",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/lantern_block.json"),
    ),
    (
        "mc_capybara",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/capybara.json"),
    ),
    (
        "mc_mini_golem",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/mini_golem.json"),
    ),
    (
        "mc_mushroom_cow",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/mushroom_cow.json"),
    ),
    (
        "mc_red_fox",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/red_fox.json"),
    ),
    (
        "mc_knight",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/knight.json"),
    ),
    (
        "mc_frost_sword",
        include_str!("../../../skills/blockrust-lowpoly/assets/minecraft/frost_sword.json"),
    ),
];

/// Result content of a tool call.
pub enum Content {
    Text(String),
    Image(Vec<u8>),
}

pub struct ToolResult {
    pub content: Vec<Content>,
    pub is_error: bool,
    pub structured: Option<Value>,
}

impl ToolResult {
    fn text(t: impl Into<String>) -> ToolResult {
        ToolResult {
            content: vec![Content::Text(t.into())],
            is_error: false,
            structured: None,
        }
    }
    fn error(t: impl Into<String>) -> ToolResult {
        ToolResult {
            content: vec![Content::Text(t.into())],
            is_error: true,
            structured: None,
        }
    }

    pub fn to_json(&self) -> Value {
        let content: Vec<Value> = self
            .content
            .iter()
            .map(|c| match c {
                Content::Text(t) => json!({"type": "text", "text": t}),
                Content::Image(png) => json!({
                    "type": "image",
                    "data": base64::engine::general_purpose::STANDARD.encode(png),
                    "mimeType": "image/png",
                }),
            })
            .collect();
        let mut o = json!({"content": content, "isError": self.is_error});
        if let Some(s) = &self.structured {
            o["structuredContent"] = s.clone();
        }
        o
    }
}

#[derive(Default)]
pub struct Session {
    pub project: Option<Project>,
    pub spec: Option<Value>,
    pub palette: Palette,
    pub path: Option<PathBuf>,
    /// Directory relative paths are resolved against.
    pub workdir: PathBuf,
    renderer: Option<Renderer>,
}

/// Camera angles (yaw, pitch in degrees) of the named views. Models face -Z.
fn view_angles(name: &str) -> Option<(f32, f32)> {
    Some(match name {
        "front" => (180.0, 8.0),
        "back" => (0.0, 8.0),
        "left" => (90.0, 8.0),
        "right" => (-90.0, 8.0),
        "top" => (180.0, 89.0),
        "three_quarter" | "hero" | "3/4" => (215.0, 22.0),
        "three_quarter_back" => (35.0, 22.0),
        "low" => (200.0, -8.0),
        _ => return None,
    })
}

fn png_bytes(img: &image::RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .expect("encoding a PNG in memory cannot fail");
    out
}

/// Lays images out in a grid (`columns` wide).
fn contact_sheet(images: &[image::RgbaImage], columns: usize) -> image::RgbaImage {
    let (w, h) = (images[0].width(), images[0].height());
    let cols = columns.clamp(1, images.len()) as u32;
    let rows = (images.len() as u32).div_ceil(cols);
    let mut sheet = image::RgbaImage::from_pixel(w * cols, h * rows, image::Rgba([0, 0, 0, 255]));
    for (i, img) in images.iter().enumerate() {
        let (x, y) = ((i as u32 % cols) * w, (i as u32 / cols) * h);
        image::imageops::overlay(&mut sheet, img, x as i64, y as i64);
    }
    sheet
}

fn str_arg<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
}

/// Accepts a JSON object or a JSON string holding one (some clients send strings).
fn object_arg(args: &Map<String, Value>, key: &str) -> Result<Option<Value>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => serde_json::from_str(s)
            .map(Some)
            .map_err(|e| format!("\"{key}\" is not valid JSON: {e}")),
        Some(v) => Ok(Some(v.clone())),
    }
}

impl Session {
    pub fn new(workdir: PathBuf) -> Session {
        Session {
            workdir,
            ..Default::default()
        }
    }

    fn resolve(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        let p = if let Some(rest) = path.strip_prefix("~/") {
            std::env::var_os("HOME")
                .map_or_else(|| p.to_path_buf(), |h| PathBuf::from(h).join(rest))
        } else {
            p.to_path_buf()
        };
        if p.is_absolute() {
            p
        } else {
            self.workdir.join(p)
        }
    }

    fn renderer(&mut self) -> Result<&mut Renderer, String> {
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        Ok(self.renderer.as_mut().expect("just created"))
    }

    /// Renders views of the current model, optionally posed at `time` of an animation.
    pub fn render(
        &mut self,
        views: &[String],
        size: u32,
        animation: Option<&str>,
        times: &[f64],
        grid: bool,
    ) -> Result<image::RgbaImage, String> {
        self.render_display(views, size, animation, times, grid, None)
    }

    /// Like `render`, optionally showing a Java display slot transform
    /// (`gui`, `thirdperson_righthand`, ...).
    pub fn render_display(
        &mut self,
        views: &[String],
        size: u32,
        animation: Option<&str>,
        times: &[f64],
        grid: bool,
        display: Option<&str>,
    ) -> Result<image::RgbaImage, String> {
        let project = self
            .project
            .clone()
            .ok_or("no model yet: call build_model first")?;
        let anim = match animation {
            Some(name) => Some(
                project
                    .animations
                    .iter()
                    .find(|a| a.name == name || a.name.ends_with(&format!(".{name}")))
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "no animation \"{name}\" (have: {})",
                            project
                                .animations
                                .iter()
                                .map(|a| a.name.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })?,
            ),
            None => None,
        };
        let model_matrix = match display {
            Some(slot) => {
                let d = project.extra.get("display").and_then(|d| d.get(slot)).ok_or_else(|| {
                    format!("this model has no display settings for \"{slot}\" (Java blocks/items have gui, ground, fixed, head, thirdperson_righthand, firstperson_righthand...)")
                })?;
                let v = |k: &str, def: f32| -> glam::Vec3 {
                    let a = d.get(k).and_then(Value::as_array);
                    let g = |i: usize| {
                        a.and_then(|a| a.get(i))
                            .and_then(Value::as_f64)
                            .map_or(def, |x| x as f32)
                    };
                    glam::Vec3::new(g(0), g(1), g(2))
                };
                let r = v("rotation", 0.0);
                let rot = bb_core::transform::rotation_quat([r.x as f64, r.y as f64, r.z as f64]);
                let c = glam::Vec3::splat(8.0);
                Some(
                    glam::Mat4::from_translation(c + v("translation", 0.0))
                        * glam::Mat4::from_scale_rotation_translation(
                            v("scale", 1.0),
                            rot,
                            glam::Vec3::ZERO,
                        )
                        * glam::Mat4::from_translation(-c),
                )
            }
            None => None,
        };
        let mut base = bb_render::headless::framed_camera(&project);
        base.distance *= 0.8;
        let dir = self
            .path
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        // Java blocks and items are seen from the south (+Z) in the game's
        // inventory, entities face north (-Z): "front" follows that.
        let item_like = project.meta.model_format == "java_block";
        let mut sampler = bb_anim::Sampler::default();
        let mut frames = Vec::new();
        let times: Vec<f64> = if times.is_empty() {
            vec![0.0]
        } else {
            times.to_vec()
        };
        let renderer = self.renderer()?;
        for t in &times {
            let pose = anim.as_ref().map(|a| sampler.pose(&project, a, *t));
            for v in views {
                let (mut yaw, pitch) =
                    view_angles(v).ok_or_else(|| format!("unknown view \"{v}\" (front, back, left, right, top, three_quarter, three_quarter_back, low)"))?;
                if item_like {
                    yaw += 180.0;
                }
                let camera = OrbitCamera {
                    yaw: yaw.to_radians(),
                    pitch: pitch.to_radians(),
                    ..base
                };
                let options = SceneOptions {
                    show_grid: grid,
                    pose: pose.clone(),
                    model_matrix,
                    ..Default::default()
                };
                frames.push(renderer.render(
                    &project,
                    dir.as_deref(),
                    [size, size],
                    &camera,
                    &options,
                )?);
            }
        }
        let columns = if times.len() > 1 && views.len() == 1 {
            times.len().min(4)
        } else {
            views.len()
        };
        Ok(contact_sheet(&frames, columns))
    }

    fn set_model(&mut self, spec: Value) -> Result<Value, String> {
        let (project, palette, stats) = spec::build(&spec)?;
        let summary = stats.to_json(&project, &palette);
        self.project = Some(project);
        self.palette = palette;
        self.spec = Some(spec);
        Ok(summary)
    }

    /// Builds several versions of a model (colours, rarities, block states,
    /// or a whole tool set), saves each, previews them side by side and
    /// optionally exports them together. The current model stays the same.
    fn make_variants(&mut self, args: &Map<String, Value>) -> Result<ToolResult, String> {
        let set = str_arg(args, "set");
        let mut list: Vec<Value> = match args.get("variants") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        };
        let base: Value = if let Some(s) = set {
            if s != "tools" {
                return Err(format!("unknown set \"{s}\" (tools)"));
            }
            let material = str_arg(args, "material_name")
                .unwrap_or("custom")
                .to_owned();
            let palette = args.get("palette").cloned().unwrap_or_else(|| json!({}));
            if list.is_empty() {
                for b in ["sword", "pickaxe", "axe", "shovel", "hoe"] {
                    list.push(json!({"name": format!("{} {}", material, b).replace('_', " "), "template": "item", "build": b, "palette": palette}));
                }
            }
            json!({"template": "item", "build": "sword"})
        } else {
            self.spec
                .clone()
                .ok_or("no model: build one first, or pass \"set\": \"tools\"")?
        };
        if list.is_empty() {
            return Err("give \"variants\": [{\"name\": ..., \"palette\": {...}}, ...] or \"set\": \"tools\"".into());
        }
        let dir = self.resolve(str_arg(args, "save_dir").unwrap_or("variants"));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let saved_project = self.project.take();
        let saved_spec = self.spec.take();
        let saved_palette = self.palette.clone();
        let saved_path = self.path.take();
        let mut built: Vec<(String, Project)> = Vec::new();
        let mut files = Vec::new();
        let mut images = Vec::new();
        let mut errors = Vec::new();
        for (i, v) in list.iter().enumerate() {
            let mut spec = base.clone();
            if let (Value::Object(s), Value::Object(o)) = (&mut spec, v) {
                for (k, val) in o {
                    match (k.as_str(), s.get_mut(k), val) {
                        ("palette" | "colors", Some(Value::Object(dst)), Value::Object(src)) => {
                            for (pk, pv) in src {
                                dst.insert(pk.clone(), pv.clone());
                            }
                        }
                        ("state", _, _) => {}
                        _ => {
                            s.insert(k.clone(), val.clone());
                        }
                    }
                }
            }
            let state = v
                .get("state")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| i.to_string());
            match crate::spec::build(&spec) {
                Ok((project, palette, _)) => {
                    let id = crate::packs::model_id(&project);
                    let path = match v.get("state").and_then(Value::as_str) {
                        Some(st) => dir.join(format!("{id}_{st}.bbmodel")),
                        None => dir.join(format!("{id}.bbmodel")),
                    };
                    std::fs::write(&path, bb_formats::bbmodel::compile(&project, false))
                        .map_err(|e| e.to_string())?;
                    files.push(path.display().to_string());
                    self.project = Some(project.clone());
                    self.palette = palette;
                    if let Ok(img) = self.render(&["three_quarter".into()], 256, None, &[], false) {
                        images.push(img);
                    }
                    built.push((state, project));
                }
                Err(e) => errors.push(format!("variant {i}: {e}")),
            }
        }
        self.project = saved_project;
        self.spec = saved_spec;
        self.palette = saved_palette;
        self.path = saved_path;
        // Optional export of all of them together.
        let mut export_text = String::new();
        if let Some(Value::Object(ex)) = args.get("export") {
            let format = ex
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("java_resource_pack");
            let out = self.resolve(
                ex.get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("variants_pack"),
            );
            let ns = ex
                .get("namespace")
                .and_then(Value::as_str)
                .unwrap_or("blockrust");
            let mut written: Vec<PathBuf> = Vec::new();
            if let Some(prop) = ex.get("property").and_then(Value::as_str) {
                let block_id = ex
                    .get("block_id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        built
                            .first()
                            .map(|b| crate::packs::model_id(&b.1))
                            .unwrap_or_default()
                    });
                written = crate::mcextra::java_block_states(&built, &out, ns, &block_id, prop)?;
            } else {
                for (_, p) in &built {
                    let w = match format {
                        "java_resource_pack" => crate::packs::java_resource_pack(p, &out, ns)?,
                        "bedrock_addon" => crate::packs::bedrock_addon(
                            p,
                            &out.join(crate::packs::model_id(p)),
                            ns,
                        )?,
                        "geckolib" => crate::mcextra::geckolib(p, &out, ns)?,
                        other => {
                            return Err(format!(
                                "export.format \"{other}\": use java_resource_pack, bedrock_addon or geckolib"
                            ));
                        }
                    };
                    written.extend(w);
                }
                written.sort();
                written.dedup();
            }
            export_text = format!(
                "\nExported {} files (last: {}).",
                written.len(),
                written
                    .last()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()
            );
        }
        let mut result = ToolResult::text(format!(
            "Built {} variants:\n{}{}{}",
            built.len(),
            files.join("\n"),
            if errors.is_empty() {
                String::new()
            } else {
                format!("\nErrors:\n{}", errors.join("\n"))
            },
            export_text
        ));
        if !images.is_empty() {
            let (w, h) = (images[0].width(), images[0].height());
            let mut sheet = image::RgbaImage::new(w * images.len() as u32, h);
            for (i, img) in images.iter().enumerate() {
                image::imageops::overlay(&mut sheet, img, (i as u32 * w) as i64, 0);
            }
            result
                .content
                .push(Content::Text("Variants, left to right:".into()));
            result.content.push(Content::Image(png_bytes(&sheet)));
        }
        Ok(result)
    }

    fn save_to(&mut self, path: &Path) -> Result<(), String> {
        let project = self.project.as_ref().ok_or("no model yet")?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, bb_formats::bbmodel::compile(project, false))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    /// Text summary + a three-quarter preview, after a build or an edit.
    fn built(&mut self, mut summary: Value, log: Option<Vec<String>>, preview: bool) -> ToolResult {
        let mut text = String::new();
        // A quick quality review rides along with every build.
        if let Some(p) = &self.project {
            let r = crate::review::review(p);
            summary["review"] = json!({
                "score": r.score,
                "findings": r.findings.iter().map(|f| format!("[{}] {}", f.level, f.message)).collect::<Vec<_>>(),
            });
        }
        if let Some(log) = log {
            text.push_str(&format!("Changes: {}\n", log.join("; ")));
        }
        if let Some(p) = self.path.clone() {
            match self.save_to(&p) {
                Ok(()) => text.push_str(&format!("Saved to {}\n", p.display())),
                Err(e) => text.push_str(&format!("Not saved: {e}\n")),
            }
        }
        text.push_str(&serde_json::to_string_pretty(&summary).unwrap_or_default());
        let mut result = ToolResult::text(text);
        result.structured = Some(summary);
        if preview {
            match self.render(
                &["three_quarter".into(), "front".into()],
                384,
                None,
                &[],
                true,
            ) {
                Ok(img) => {
                    result.content.push(Content::Text(
                        "Preview (left: three-quarter view, right: front view). Check proportions, silhouette and colors before continuing.".into(),
                    ));
                    result.content.push(Content::Image(png_bytes(&img)));
                }
                Err(e) => result
                    .content
                    .push(Content::Text(format!("(no preview: {e})"))),
            }
        }
        result
    }

    pub fn call(&mut self, name: &str, args: &Map<String, Value>) -> ToolResult {
        match self.dispatch(name, args) {
            Ok(r) => r,
            Err(e) => ToolResult::error(e),
        }
    }

    fn dispatch(&mut self, name: &str, args: &Map<String, Value>) -> Result<ToolResult, String> {
        let preview = args.get("preview").and_then(Value::as_bool).unwrap_or(true);
        match name {
            "get_guide" => {
                let topic = str_arg(args, "topic").unwrap_or("all");
                let mut text = String::new();
                if topic != "spec" {
                    text.push_str(GUIDE);
                    text.push_str("\n\n");
                }
                if topic == "minecraft" {
                    text.clear();
                    text.push_str(MINECRAFT_GUIDE);
                } else if topic != "design" {
                    text.push_str(SPEC_REFERENCE);
                    text.push_str("\n\n");
                    text.push_str(MINECRAFT_GUIDE);
                }
                Ok(ToolResult::text(text))
            }
            "list_examples" => {
                let names: Vec<Value> = EXAMPLES
                    .iter()
                    .map(|(n, s)| {
                        let v: Value = serde_json::from_str(s).unwrap_or_default();
                        json!({"name": n, "description": v.get("description").cloned().unwrap_or_default()})
                    })
                    .collect();
                Ok(ToolResult::text(
                    serde_json::to_string_pretty(&names).unwrap_or_default(),
                ))
            }
            "get_example" => {
                let n = str_arg(args, "name").ok_or("missing \"name\"")?;
                let (_, s) = EXAMPLES
                    .iter()
                    .find(|(x, _)| *x == n)
                    .ok_or_else(|| format!("no example \"{n}\" (try list_examples)"))?;
                Ok(ToolResult::text(*s))
            }
            "build_model" => {
                let spec =
                    object_arg(args, "spec")?.ok_or("missing \"spec\" (the model description)")?;
                if let Some(p) = str_arg(args, "save_path") {
                    self.path = Some(self.resolve(p));
                }
                let summary = self.set_model(spec)?;
                Ok(self.built(summary, None, preview))
            }
            "edit_model" => {
                let mut spec = self
                    .spec
                    .clone()
                    .ok_or("no model to edit: call build_model (or open_model on a Blockrust-built file) first")?;
                let changes: Map<String, Value> = args
                    .iter()
                    .filter(|(k, _)| k.as_str() != "preview")
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                let log = spec::edit(&mut spec, &changes)?;
                let summary = self.set_model(spec)?;
                Ok(self.built(summary, Some(log), preview))
            }
            "make_variants" => self.make_variants(args),
            "palette_from_image" => {
                let bytes = if let Some(p) = str_arg(args, "path") {
                    std::fs::read(self.resolve(p)).map_err(|e| format!("cannot read {p}: {e}"))?
                } else if let Some(d) = str_arg(args, "data") {
                    let b64 = d.split_once("base64,").map_or(d, |(_, b)| b);
                    base64::engine::general_purpose::STANDARD
                        .decode(b64.trim())
                        .map_err(|e| format!("\"data\" is not base64: {e}"))?
                } else {
                    return Err(
                        "give \"path\" (an image file) or \"data\" (base64 PNG/JPEG)".into(),
                    );
                };
                let img = image::load_from_memory(&bytes)
                    .map_err(|e| format!("not an image: {e}"))?
                    .to_rgba8();
                let k = args.get("colors").and_then(Value::as_u64).unwrap_or(7) as usize;
                let v = crate::refimg::from_image(&img, k);
                let mut out = ToolResult::text(format!(
                    "Colours of the reference (background removed), most common first, and a palette for templates (main, dark, belly, accent, ink). Put \"palette\" in the spec, adjust by eye, and keep proportions from the reference:\n{}",
                    serde_json::to_string_pretty(&v).unwrap_or_default()
                ));
                out.structured = Some(v);
                Ok(out)
            }
            "review_model" => {
                let p = self
                    .project
                    .as_ref()
                    .ok_or("no model yet: build or open one first")?;
                let r = crate::review::review(p).to_json();
                let mut out = ToolResult::text(format!(
                    "Quality review (fix problems first, then warnings; re-run after edits):\n{}",
                    serde_json::to_string_pretty(&r).unwrap_or_default()
                ));
                out.structured = Some(r);
                Ok(out)
            }
            "get_model" => {
                let spec = self.spec.as_ref().ok_or("no model yet")?;
                let mut r =
                    ToolResult::text(serde_json::to_string_pretty(spec).unwrap_or_default());
                r.structured = Some(json!({"spec": spec}));
                Ok(r)
            }
            "render_preview" => {
                let views: Vec<String> = match args.get("views") {
                    Some(Value::Array(a)) => a
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect(),
                    Some(Value::String(s)) => vec![s.clone()],
                    _ => vec!["three_quarter".into()],
                };
                let views = if views.is_empty() {
                    vec!["three_quarter".into()]
                } else {
                    views
                };
                let size = args
                    .get("size")
                    .and_then(Value::as_u64)
                    .unwrap_or(512)
                    .clamp(128, 1024) as u32;
                let animation = str_arg(args, "animation");
                let mut times: Vec<f64> = match args.get("times") {
                    Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).collect(),
                    _ => Vec::new(),
                };
                if let Some(t) = args.get("time").and_then(Value::as_f64) {
                    times = vec![t];
                }
                if animation.is_some() && times.is_empty() {
                    // Default: 4 frames across the animation.
                    let project = self.project.as_ref().ok_or("no model yet")?;
                    let length = project
                        .animations
                        .iter()
                        .find(|a| {
                            animation
                                .is_some_and(|n| a.name == n || a.name.ends_with(&format!(".{n}")))
                        })
                        .map_or(1.0, |a| a.length.max(0.1));
                    times = (0..4)
                        .map(|i| (length * i as f64 / 4.0 * 1000.0).round() / 1000.0)
                        .collect();
                }
                let grid = args.get("grid").and_then(Value::as_bool).unwrap_or(true);
                let img = self.render_display(
                    &views,
                    size,
                    animation,
                    &times,
                    grid,
                    str_arg(args, "display"),
                )?;
                let png = png_bytes(&img);
                let mut r = ToolResult::text(format!(
                    "Rendered views {views:?}{}.",
                    if times.len() > 1 || animation.is_some() {
                        format!(" at times {times:?} (left to right, top to bottom)")
                    } else {
                        String::new()
                    }
                ));
                if let Some(p) = str_arg(args, "save_path") {
                    let path = self.resolve(p);
                    std::fs::write(&path, &png).map_err(|e| e.to_string())?;
                    r.content
                        .push(Content::Text(format!("Saved image to {}", path.display())));
                }
                r.content.push(Content::Image(png));
                Ok(r)
            }
            "save_model" => {
                let p =
                    str_arg(args, "path").ok_or("missing \"path\" (e.g. models/fox.bbmodel)")?;
                let mut path = self.resolve(p);
                if path.extension().is_none() {
                    path.set_extension("bbmodel");
                }
                self.save_to(&path)?;
                Ok(ToolResult::text(format!(
                    "Saved {}. Open it in Blockrust or Blockbench; later edits are saved there automatically (the Blockrust app reloads the file live).",
                    path.display()
                )))
            }
            "open_model" => {
                let p = str_arg(args, "path").ok_or("missing \"path\"")?;
                let path = self.resolve(p);
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                let project = bb_formats::bbmodel::parse(&text).map_err(|e| e.to_string())?;
                self.path = Some(path.clone());
                if let Some(spec) = project.extra.get("blockrust_spec").cloned() {
                    let summary = self.set_model(spec)?;
                    // Keep the file's own project (it may have been edited in the app).
                    self.project = Some(project);
                    Ok(self.built(
                        summary,
                        Some(vec![format!("opened {}", path.display())]),
                        preview,
                    ))
                } else {
                    let n = project.elements.len();
                    self.project = Some(project);
                    self.spec = None;
                    Ok(ToolResult::text(format!(
                        "Opened {} ({n} elements). It was not built by Blockrust, so it can be previewed and exported but not edited with edit_model; rebuild it with build_model to edit.",
                        path.display()
                    )))
                }
            }
            "export_model" => {
                let format = str_arg(args, "format").ok_or("missing \"format\"")?;
                let p = str_arg(args, "path").ok_or("missing \"path\"")?;
                let path = self.resolve(p);
                let project = self.project.clone().ok_or("no model yet")?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let written: Vec<String> = match format {
                    "bbmodel" => {
                        self.save_to(&path)?;
                        vec![path.display().to_string()]
                    }
                    "obj" => crate::obj::export(&project, &path, None)?,
                    "gltf" => {
                        let path = path.with_extension("gltf");
                        std::fs::write(&path, crate::gltf::to_gltf(&project))
                            .map_err(|e| e.to_string())?;
                        vec![path.display().to_string()]
                    }
                    "glb" => {
                        let path = path.with_extension("glb");
                        std::fs::write(&path, crate::gltf::to_glb(&project))
                            .map_err(|e| e.to_string())?;
                        vec![path.display().to_string()]
                    }
                    "bedrock_geometry" => {
                        if project.elements.iter().any(|e| e.as_mesh().is_some()) {
                            return Err("Bedrock geometry only has boxes: this model uses meshes (spheres, cones...). Export obj or bbmodel, or rebuild with boxes only and \"format\": \"bedrock\".".into());
                        }
                        std::fs::write(&path, bb_formats::bedrock::compile(&project))
                            .map_err(|e| e.to_string())?;
                        vec![path.display().to_string()]
                    }
                    "bedrock_animation" => {
                        std::fs::write(&path, bb_anim::bedrock::compile(&project))
                            .map_err(|e| e.to_string())?;
                        vec![path.display().to_string()]
                    }
                    "java_resource_pack" | "bedrock_addon" | "geckolib" => {
                        let ns: String = str_arg(args, "namespace")
                            .unwrap_or("blockrust")
                            .to_ascii_lowercase()
                            .chars()
                            .map(|c| {
                                if c.is_ascii_alphanumeric() || c == '_' {
                                    c
                                } else {
                                    '_'
                                }
                            })
                            .collect();
                        let files = match format {
                            "java_resource_pack" => {
                                crate::packs::java_resource_pack(&project, &path, &ns)?
                            }
                            "geckolib" => crate::mcextra::geckolib(&project, &path, &ns)?,
                            _ => crate::packs::bedrock_addon(&project, &path, &ns)?,
                        };
                        let item = crate::mcextra::kind_of(&project) == "item";
                        let how = match format {
                            "java_resource_pack" => {
                                "Put the .zip in .minecraft/resourcepacks and enable it. Give yourself the item with /give @s <base item>[item_model=\"NS:ID\"] (1.21.4+), or use the model in your own pack/mod."
                            }
                            "geckolib" => {
                                "Copy assets/NS into your mod's resources (Fabric/Forge/NeoForge with GeckoLib 4); the java/ folder has Model, Renderer and Entity/Item classes to adapt. This is how Java gets animated mobs and animated items."
                            }
                            _ if item => {
                                "Double-click the .mcaddon to import it and enable both packs in a world; the item (an attachable: the 3D model shows in the hand and plays its animations) is in the creative inventory, or /give @s NS:ID. Fine-tune the hold poses in the attachable's animation file if needed."
                            }
                            _ => {
                                "Double-click the .mcaddon to import it, enable both packs in a world, and spawn the mob with its spawn egg or /summon NS:ID."
                            }
                        };
                        let id = project
                            .extra
                            .get("model_identifier")
                            .and_then(Value::as_str)
                            .unwrap_or("model");
                        return Ok(ToolResult::text(format!(
                            "Wrote {} files:\n{}\n\n{}",
                            files.len(),
                            files
                                .iter()
                                .map(|f| f.display().to_string())
                                .collect::<Vec<_>>()
                                .join("\n"),
                            how.replace("NS", &ns).replace("ID", id)
                        )));
                    }
                    "java_model" => {
                        if project.meta.model_format != "java_block" {
                            return Err("not a Java block/item model (use kind block/item)".into());
                        }
                        std::fs::write(&path, bb_formats::java_block::compile(&project))
                            .map_err(|e| e.to_string())?;
                        let png = path.with_extension("png");
                        if let Some(t) = project.textures.first()
                            && let Some(data) = t
                                .source
                                .as_deref()
                                .and_then(|s| s.split_once(";base64,"))
                                .map(|x| x.1)
                        {
                            use base64::Engine;
                            let bytes = base64::engine::general_purpose::STANDARD
                                .decode(data)
                                .map_err(|e| e.to_string())?;
                            std::fs::write(&png, bytes).map_err(|e| e.to_string())?;
                        }
                        vec![path.display().to_string(), png.display().to_string()]
                    }
                    "png" => {
                        let img = self.render(&["three_quarter".into()], 1024, None, &[], false)?;
                        img.save(&path).map_err(|e| e.to_string())?;
                        vec![path.display().to_string()]
                    }
                    other => {
                        return Err(format!(
                            "unknown format \"{other}\" (bbmodel, java_resource_pack, bedrock_addon, obj, java_model, bedrock_geometry, bedrock_animation, png)"
                        ));
                    }
                };
                Ok(ToolResult::text(format!("Wrote {}", written.join(", "))))
            }
            "open_in_app" => {
                let path = match str_arg(args, "path") {
                    Some(p) => self.resolve(p),
                    None => self
                        .path
                        .clone()
                        .ok_or("save the model first (save_model) or pass \"path\"")?,
                };
                if self.project.is_some() && Some(&path) != self.path.as_ref() {
                    self.save_to(&path)?;
                }
                let exe = std::env::current_exe()
                    .ok()
                    .and_then(|e| {
                        e.parent().map(|d| {
                            d.join(if cfg!(windows) {
                                "blockrust.exe"
                            } else {
                                "blockrust"
                            })
                        })
                    })
                    .filter(|p| p.exists())
                    .unwrap_or_else(|| PathBuf::from("blockrust"));
                std::process::Command::new(&exe)
                    .arg(&path)
                    .spawn()
                    .map_err(|e| format!("cannot start {}: {e} (is the Blockrust app installed next to blockrust-mcp?)", exe.display()))?;
                Ok(ToolResult::text(format!(
                    "Opened {} in Blockrust. It reloads the file whenever this server saves it, so edits show up live.",
                    path.display()
                )))
            }
            other => Err(format!("unknown tool \"{other}\"")),
        }
    }
}

/// Tool definitions for `tools/list`.
pub fn definitions() -> Value {
    let spec_schema = json!({
        "type": "object",
        "description": "Model spec. Minecraft style: {style: 'minecraft', kind: 'block'|'item'|'entity', name, palette: {name: '#hex'}, colors?: {char: colorName}, parts: [{name, parent?, pivot, mirror_x?, shapes: [{type: 'box', from, to, color, material: 'stone'|'planks'|'fur'|'metal'|..., border?, faces?: {north: {art: ['..##..'], colors}}} | {type: 'sprite', art: [16 rows]}]}], animations?: [{name, preset: 'walk'|'idle'|'attack'|..., legs, arms, head, body} | {name, bones: {...}}]}. Smooth low-poly: shapes box|sphere|cylinder|cone|pyramid|prism|plane|mesh with shading. Units: 1 = 1 pixel (16 = 1 block), y up; entities face -Z and stand on y = 0, Java blocks/items live in 0..16. Call get_guide for the full reference.",
        "additionalProperties": true
    });
    let read_only = json!({"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false});
    let builds = json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    let writes = json!({"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false});
    json!([
        {
            "name": "get_guide",
            "title": "Low-poly design guide and spec reference",
            "description": "Read this first. Returns the art direction and the full reference of the model spec used by build_model, for Minecraft-style models (blocks, items, swords, entities with pixel-art textures, box UV and animation presets) and smooth low-poly models.",
            "inputSchema": {"type": "object", "properties": {"topic": {"type": "string", "enum": ["all", "design", "spec", "minecraft"], "description": "Default all. 'minecraft' = the Minecraft-style guide (blocks, items, entities, pixel art, presets, packs)."}}},
            "annotations": read_only
        },
        {
            "name": "list_examples",
            "title": "List example models",
            "description": "Lists the built-in example specs (animals, plants, buildings, props) that show good low-poly technique.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        },
        {
            "name": "get_example",
            "title": "Get an example spec",
            "description": "Returns one example spec as JSON. Study it or pass it (modified) to build_model.",
            "inputSchema": {"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]},
            "annotations": read_only
        },
        {
            "name": "build_model",
            "title": "Build a low-poly model",
            "description": "Builds a complete model (geometry, palette texture, bones and animations) from a spec, replacing the current one. Returns a summary and a preview image: look at it and fix problems with edit_model.",
            "inputSchema": {"type": "object", "properties": {
                "spec": spec_schema,
                "save_path": {"type": "string", "description": "Optional .bbmodel path; the model is then saved after this and every later edit."},
                "preview": {"type": "boolean", "description": "Return a preview image (default true)."}
            }, "required": ["spec"]},
            "annotations": builds
        },
        {
            "name": "edit_model",
            "title": "Edit the current model",
            "description": "Changes the current model by name: upsert_parts replaces or adds whole parts, remove_parts deletes them, palette changes or adds colors, upsert_animations / remove_animations handle animations. Returns the new summary and preview.",
            "inputSchema": {"type": "object", "properties": {
                "palette": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Colors to change or add, e.g. {\"fur\": \"#d9773b\"}."},
                "upsert_parts": {"type": "array", "items": {"type": "object"}, "description": "Complete part objects (same format as in the spec)."},
                "remove_parts": {"type": "array", "items": {"type": "string"}},
                "upsert_animations": {"type": "array", "items": {"type": "object"}},
                "remove_animations": {"type": "array", "items": {"type": "string"}},
                "name": {"type": "string"},
                "shading": {"type": "string", "enum": ["flat", "gradient", "facets"]},
                "preview": {"type": "boolean"}
            }},
            "annotations": builds
        },
        {
            "name": "make_variants",
            "title": "Make variants or a set",
            "description": "Builds several versions of the current model in one go: colour variants and rarities (\"variants\": [{\"name\": \"Frost Sword\", \"palette\": {...}}]), block states (give each a \"state\" and export with \"property\", e.g. a door open/closed or crop ages: one Java pack with a blockstate), or a whole tool set from one material (\"set\": \"tools\", \"palette\": {\"main\": ..., \"dark\": ..., \"belly\": ...}). Each variant may override any spec key (parts, face, markings...). Saves .bbmodel files, returns a side-by-side preview, and can export them all together. The current model is unchanged.",
            "inputSchema": {"type": "object", "properties": {
                "variants": {"type": "array", "items": {"type": "object"}, "description": "Overrides per variant: name, palette (merged), any other spec key, and optional state (for block states)."},
                "set": {"type": "string", "enum": ["tools"], "description": "Instead of variants of the current model: sword, pickaxe, axe, shovel and hoe in one material."},
                "material_name": {"type": "string", "description": "With set: the material word in the names (e.g. \"ruby\")."},
                "palette": {"type": "object", "description": "With set: colours (main, dark, belly, trim, accent, wood, wood_dark)."},
                "save_dir": {"type": "string", "description": "Folder for the .bbmodel files (default variants)."},
                "export": {"type": "object", "description": "{format: java_resource_pack|bedrock_addon|geckolib, path, namespace, property?, block_id?}. With property, the variants become the states of one block."}
            }},
            "annotations": builds
        },
        {
            "name": "palette_from_image",
            "title": "Palette from a reference image",
            "description": "Extracts the colours of a reference image (a drawing, screenshot or photo the user shared) with the background removed, and maps them to template roles (main, dark, belly, accent, ink). Use it to match a mob or item to its reference; read the proportions from the image yourself.",
            "inputSchema": {"type": "object", "properties": {
                "path": {"type": "string", "description": "Image file on this computer."},
                "data": {"type": "string", "description": "Or the image as base64 (a data: URL is fine)."},
                "colors": {"type": "integer", "description": "How many colours (2-12, default 7)."}
            }},
            "annotations": read_only
        },
        {
            "name": "review_model",
            "title": "Review model quality",
            "description": "Checks the current model like an experienced Minecraft modeler would: flat or noisy textures, low contrast, a mob without a face, pivots away from the joints, z-fighting, floating cubes, entities sinking into the ground, limbs that never animate. Returns a 0-100 score and concrete fixes. Run it before showing a model and fix what it reports.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        },
        {
            "name": "get_model",
            "title": "Get the current spec",
            "description": "Returns the spec of the current model, to review it before editing.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        },
        {
            "name": "render_preview",
            "title": "Render the model",
            "description": "Renders the current model from one or more views, optionally posed by an animation at given times (a contact sheet). Use it to check every side and every animation.",
            "inputSchema": {"type": "object", "properties": {
                "views": {"type": "array", "items": {"type": "string", "enum": ["three_quarter", "front", "back", "left", "right", "top", "three_quarter_back", "low"]}},
                "animation": {"type": "string", "description": "Animation name (short or full)."},
                "times": {"type": "array", "items": {"type": "number"}, "description": "Seconds; default 4 frames across the animation."},
                "size": {"type": "integer", "description": "Pixels per view, 128-1024 (default 512)."},
                "grid": {"type": "boolean"},
                "display": {"type": "string", "description": "Java blocks/items: preview a display slot (gui, ground, fixed, head, thirdperson_righthand, firstperson_righthand)."},
                "save_path": {"type": "string", "description": "Also write the PNG here."}
            }},
            "annotations": read_only
        },
        {
            "name": "save_model",
            "title": "Save as .bbmodel",
            "description": "Saves the model as a Blockbench project (.bbmodel), which opens in Blockrust and Blockbench. Later edits are saved to the same file.",
            "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"]},
            "annotations": writes
        },
        {
            "name": "open_model",
            "title": "Open a .bbmodel",
            "description": "Opens a .bbmodel. Files built by Blockrust can be edited further with edit_model.",
            "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}, "preview": {"type": "boolean"}}, "required": ["path"]},
            "annotations": read_only
        },
        {
            "name": "export_model",
            "title": "Export",
            "description": "Exports the model. For Minecraft: java_resource_pack (folder + .zip: model, texture [+ .mcmeta flipbook when the spec has texture_animation], item definition/blockstate); bedrock_addon (.mcaddon: mobs get geometry, animations, client entity, AI and spawn egg; items become attachables, a 3D animated model in the hand); geckolib (Java mods: animated mobs AND animated items, with Model/Renderer/Entity/Item classes); java_model (.json + .png); bedrock_geometry / bedrock_animation. Also gltf/glb (Blender, Unity, Godot, web; with animations), obj (+mtl+png), png (1024 px render) and bbmodel.",
            "inputSchema": {"type": "object", "properties": {
                "format": {"type": "string", "enum": ["java_resource_pack", "bedrock_addon", "geckolib", "gltf", "glb", "java_model", "bedrock_geometry", "bedrock_animation", "obj", "png", "bbmodel"]},
                "path": {"type": "string", "description": "File path, or a folder path for packs (a .zip/.mcaddon is written next to it)."},
                "namespace": {"type": "string", "description": "Packs only: resource namespace (default blockrust)."}
            }, "required": ["format", "path"]},
            "annotations": writes
        },
        {
            "name": "open_in_app",
            "title": "Open in the Blockrust app",
            "description": "Opens the saved model in the Blockrust desktop editor on this computer. The app reloads the file live whenever the model is edited here.",
            "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}},
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        }
    ])
}
