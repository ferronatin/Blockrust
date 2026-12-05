//! Plugins: small Rhai scripts that change the project. A plugin is a
//! `.rhai` file in the plugins folder (next to the program, or in the user
//! config folder) with a header and one function per action:
//!
//! ```text
//! // name: Snap to pixels
//! // description: Rounds every cube to whole pixels.
//! // author: you
//! // action: snap | Snap to pixels
//!
//! fn snap(project, selected) {
//!     for e in project.elements { ... }
//!     project
//! }
//! ```
//!
//! `project` is the `.bbmodel` JSON as a Rhai map, `selected` the UUIDs of
//! the selection; the function returns the (changed) project. Scripts run
//! sandboxed (no files, no network) with an operation limit, and every run
//! is one undo step.

use std::path::{Path, PathBuf};

use rhai::{Dynamic, Engine, Scope};
use serde_json::Value;

pub struct Action {
    pub id: String,
    pub name: String,
}

pub struct Plugin {
    pub name: String,
    pub description: String,
    pub author: String,
    pub actions: Vec<Action>,
    pub source: String,
    pub path: Option<PathBuf>,
}

#[derive(Default)]
pub struct Plugins {
    pub list: Vec<Plugin>,
    pub open: bool,
    pub message: Option<String>,
}

const BUILTIN: &[(&str, &str)] = &[
    (
        "snap_pixels.rhai",
        include_str!("../assets/plugins/snap_pixels.rhai"),
    ),
    (
        "ground_center.rhai",
        include_str!("../assets/plugins/ground_center.rhai"),
    ),
    (
        "scale_model.rhai",
        include_str!("../assets/plugins/scale_model.rhai"),
    ),
    (
        "rename_sequence.rhai",
        include_str!("../assets/plugins/rename_sequence.rhai"),
    ),
];

fn parse(source: &str, path: Option<PathBuf>, fallback: &str) -> Plugin {
    let mut p = Plugin {
        name: fallback.trim_end_matches(".rhai").replace('_', " "),
        description: String::new(),
        author: String::new(),
        actions: Vec::new(),
        source: source.to_owned(),
        path,
    };
    for line in source.lines() {
        let Some(rest) = line.trim().strip_prefix("//") else {
            if !line.trim().is_empty() {
                break;
            }
            continue;
        };
        let rest = rest.trim();
        if let Some((k, v)) = rest.split_once(':') {
            let v = v.trim().to_owned();
            match k.trim() {
                "name" => p.name = v,
                "description" => p.description = v,
                "author" => p.author = v,
                "action" => {
                    let (id, name) = v
                        .split_once('|')
                        .map_or((v.as_str(), v.as_str()), |(a, b)| (a.trim(), b.trim()));
                    p.actions.push(Action {
                        id: id.to_owned(),
                        name: name.to_owned(),
                    });
                }
                _ => {}
            }
        }
    }
    p
}

/// Folders searched for plugins: `plugins/` next to the program, then the
/// user's config folder (`%APPDATA%\Blockrust\plugins`, `~/.config/blockrust/plugins`).
pub fn folders() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        out.push(dir.join("plugins"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        out.push(Path::new(&appdata).join("Blockrust").join("plugins"));
    } else if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        out.push(Path::new(&xdg).join("blockrust").join("plugins"));
    } else if let Some(home) = std::env::var_os("HOME") {
        out.push(
            Path::new(&home)
                .join(".config")
                .join("blockrust")
                .join("plugins"),
        );
    }
    out
}

impl Plugins {
    pub fn load() -> Plugins {
        let mut list: Vec<Plugin> = BUILTIN.iter().map(|(n, s)| parse(s, None, n)).collect();
        for dir in folders() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "rhai"))
                .collect();
            files.sort();
            for f in files {
                if let Ok(src) = std::fs::read_to_string(&f) {
                    let name = f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    list.push(parse(&src, Some(f), &name));
                }
            }
        }
        Plugins {
            list,
            open: false,
            message: None,
        }
    }

    pub fn reload(&mut self) {
        let open = self.open;
        *self = Plugins::load();
        self.open = open;
        self.message = Some(format!("{} plugins carregados", self.list.len()));
    }
}

fn engine(log: std::rc::Rc<std::cell::RefCell<Vec<String>>>) -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(50_000_000);
    e.set_max_call_levels(64);
    e.set_max_expr_depths(256, 256);
    e.set_max_string_size(4_000_000);
    e.set_max_array_size(1_000_000);
    e.set_max_map_size(1_000_000);
    e.register_fn("log", move |s: &str| log.borrow_mut().push(s.to_owned()));
    e.register_fn("new_uuid", || bb_core::new_uuid().to_string());
    // JSON integers arrive as INT and the rest as FLOAT: accept both.
    fn round_to(v: f64, step: f64) -> f64 {
        if step > 0.0 {
            (v / step).round() * step
        } else {
            v
        }
    }
    e.register_fn("round_to", round_to);
    e.register_fn("round_to", |v: i64, step: f64| round_to(v as f64, step));
    e.register_fn("round_to", |v: f64, step: i64| round_to(v, step as f64));
    e.register_fn("round_to", |v: i64, step: i64| {
        round_to(v as f64, step as f64)
    });
    e.register_fn("float", |v: i64| v as f64);
    e.register_fn("float", |v: f64| v);
    e
}

/// Runs a plugin action on the project JSON. Returns the new JSON and the log.
pub fn run(
    plugin: &Plugin,
    action: &str,
    project: Value,
    selected: &[String],
) -> Result<(Value, Vec<String>), String> {
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let engine = engine(log.clone());
    let ast = engine
        .compile(&plugin.source)
        .map_err(|e| format!("{}: {e}", plugin.name))?;
    let p: Dynamic = rhai::serde::to_dynamic(&project).map_err(|e| e.to_string())?;
    let sel: Dynamic = rhai::serde::to_dynamic(selected).map_err(|e| e.to_string())?;
    let mut scope = Scope::new();
    let out: Dynamic = engine
        .call_fn(&mut scope, &ast, action, (p, sel))
        .map_err(|e| format!("{} / {action}: {e}", plugin.name))?;
    let v: Value = rhai::serde::from_dynamic(&out)
        .map_err(|e| format!("{}: the action must return the project ({e})", plugin.name))?;
    if !v.is_object() || v.get("elements").is_none() {
        return Err(format!(
            "{}: the action must return the project map",
            plugin.name
        ));
    }
    let lines = log.borrow().clone();
    Ok((v, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> bb_core::Project {
        let mut p = bb_core::Project::new("bedrock");
        let g = p.add_group(
            bb_core::Group {
                name: "body".into(),
                origin: [0.0, 4.0, 0.0],
                ..Default::default()
            },
            None,
        );
        p.add_element(
            bb_core::Element::Cube(bb_core::Cube {
                name: "c".into(),
                from: [-2.3, 3.0, -2.0],
                to: [2.2, 7.6, 2.0],
                ..Default::default()
            }),
            Some(g),
        );
        p
    }

    #[test]
    fn builtins_parse_and_run() {
        let plugins = Plugins::load();
        assert!(plugins.list.len() >= BUILTIN.len());
        for pl in plugins.list.iter().take(BUILTIN.len()) {
            assert!(!pl.actions.is_empty(), "{}", pl.name);
            for a in &pl.actions {
                let json = bb_formats::bbmodel::to_value(&sample());
                let (out, _) = run(pl, &a.id, json, &[]).unwrap_or_else(|e| panic!("{e}"));
                bb_formats::bbmodel::parse(&out.to_string()).unwrap();
            }
        }
    }

    #[test]
    fn snap_rounds() {
        let pl = parse(BUILTIN[0].1, None, BUILTIN[0].0);
        let json = bb_formats::bbmodel::to_value(&sample());
        let (out, _) = run(&pl, &pl.actions[0].id, json, &[]).unwrap();
        let from = &out["elements"][0]["from"];
        assert_eq!(from[0].as_f64().unwrap(), -2.0);
    }
}
