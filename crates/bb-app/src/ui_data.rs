//! Menus, toolbars and icons of Blockbench's interface, generated from a
//! running Blockbench 5.2 in Brazilian Portuguese by
//! `scripts/gen_ui_assets.py` (`assets/ui/ui.json`).

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

#[derive(Clone, Debug)]
pub enum MenuEntry {
    Separator,
    Item(MenuItem),
}

#[derive(Clone, Debug, Default)]
pub struct MenuItem {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub key: String,
    /// `Some` for submenus.
    pub children: Option<Vec<MenuEntry>>,
}

#[derive(Clone, Debug)]
pub struct Menu {
    /// Blockbench menu id (`file`, `edit`, `transform`, ...).
    #[allow(dead_code)]
    pub id: String,
    pub label: String,
    pub items: Vec<MenuEntry>,
}

#[derive(Clone, Debug)]
pub enum ToolbarEntry {
    Separator,
    /// Pushes the rest of the toolbar to the right.
    Spacer,
    Item(ToolbarItem),
}

#[derive(Clone, Debug, Default)]
pub struct ToolbarItem {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// `tool`, `action`, `toggle`, `select`, `numslider`, `slider`, `bar_text`...
    pub kind: String,
    pub key: String,
    /// Options of `select` items: (value, label).
    pub options: Vec<(String, String)>,
    pub value: String,
}

pub struct UiData {
    pub menus: HashMap<String, Vec<Menu>>,
    pub toolbars: HashMap<String, HashMap<String, Vec<ToolbarEntry>>>,
    pub icons: Vec<(String, (String, u32))>,
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_owned()
}

fn entries(v: &Value) -> Vec<MenuEntry> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|e| {
                    if e.is_string() {
                        MenuEntry::Separator
                    } else {
                        MenuEntry::Item(MenuItem {
                            id: s(e, "id"),
                            name: s(e, "name"),
                            icon: s(e, "icon"),
                            key: s(e, "key"),
                            children: e.get("children").map(entries),
                        })
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn data() -> &'static UiData {
    static DATA: OnceLock<UiData> = OnceLock::new();
    DATA.get_or_init(|| {
        let root: Value = serde_json::from_str(include_str!("../assets/ui/ui.json"))
            .expect("assets/ui/ui.json is valid JSON");
        let mut menus = HashMap::new();
        for (k, list) in root["menus"].as_object().into_iter().flatten() {
            let list = list
                .as_array()
                .into_iter()
                .flatten()
                .map(|m| Menu {
                    id: s(m, "id"),
                    label: s(m, "label"),
                    items: entries(&m["items"]),
                })
                .collect();
            menus.insert(k.clone(), list);
        }
        let mut toolbars = HashMap::new();
        for (k, bars) in root["toolbars"].as_object().into_iter().flatten() {
            let mut map = HashMap::new();
            for (id, items) in bars.as_object().into_iter().flatten() {
                let list = items
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|e| match e.as_str() {
                        Some("+") => ToolbarEntry::Spacer,
                        Some(_) => ToolbarEntry::Separator,
                        None => ToolbarEntry::Item(ToolbarItem {
                            id: s(e, "id"),
                            name: s(e, "name"),
                            icon: s(e, "icon"),
                            kind: s(e, "type"),
                            key: s(e, "key"),
                            options: e
                                .get("options")
                                .and_then(Value::as_object)
                                .map(|o| {
                                    o.iter()
                                        .map(|(k, v)| {
                                            (k.clone(), v.as_str().unwrap_or(k).to_owned())
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                            value: match e.get("value") {
                                Some(Value::String(v)) => v.clone(),
                                Some(Value::Bool(b)) => b.to_string(),
                                _ => String::new(),
                            },
                        }),
                    })
                    .collect();
                map.insert(id.clone(), list);
            }
            toolbars.insert(k.clone(), map);
        }
        let icons = root["icons"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                let a = v.as_array()?;
                Some((
                    k.clone(),
                    (a.first()?.as_str()?.to_owned(), a.get(1)?.as_u64()? as u32),
                ))
            })
            .collect();
        UiData {
            menus,
            toolbars,
            icons,
        }
    })
}

/// Blockbench format class used to pick the menus and toolbars of a project.
pub fn format_key(format: &str) -> &'static str {
    match format {
        "java_block" => "java_block",
        "free" | "skin" | "image" => "free",
        _ => "bedrock",
    }
}

pub fn menus(format: Option<&str>, mode: &str) -> &'static [Menu] {
    let d = data();
    let key = match format {
        None => "start".to_owned(),
        Some(f) => format!("{}/{mode}", format_key(f)),
    };
    d.menus.get(&key).map(Vec::as_slice).unwrap_or(&[])
}

pub fn toolbar(format: &str, mode: &str, id: &str) -> &'static [ToolbarEntry] {
    let key = format!("{}/{mode}", format_key(format));
    data()
        .toolbars
        .get(&key)
        .and_then(|t| t.get(id))
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_loads() {
        let start = menus(None, "start");
        assert_eq!(start.first().map(|m| m.label.as_str()), Some("Arquivo"));
        let edit = menus(Some("bedrock"), "edit");
        assert!(edit.iter().any(|m| m.id == "transform"));
        assert!(!toolbar("bedrock", "edit", "tools").is_empty());
        assert!(data().icons.len() > 100);
    }
}
