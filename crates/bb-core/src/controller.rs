//! Bedrock animation controllers, ported from Blockbench's
//! `js/animations/animation_controllers.js`.
//!
//! A `.bbmodel` stores them as a JSON array under `animation_controllers`;
//! they stay there (in [`Project::extra`]) so unknown fields survive, and
//! this module reads and writes a typed view of them.

use serde_json::{Map, Value, json};

use crate::{Extra, Project, Uuid, new_uuid};

/// One animation played in a state, optionally with a blend value (Molang).
#[derive(Clone, Debug, PartialEq)]
pub struct StateAnimation {
    pub uuid: Uuid,
    /// Short name used in the entity file (`key`).
    pub key: String,
    /// UUID of the animation in the project, when it is one of them.
    pub animation: String,
    pub blend_value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    pub uuid: Uuid,
    /// UUID of the target state.
    pub target: String,
    /// Molang condition; the transition happens when it is non-zero.
    pub condition: String,
}

/// A particle or sound played when the state is entered.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StateEffect {
    pub effect: String,
    pub locator: String,
    pub pre_effect_script: String,
    pub bind_to_actor: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub uuid: Uuid,
    pub name: String,
    pub animations: Vec<StateAnimation>,
    pub transitions: Vec<Transition>,
    pub particles: Vec<StateEffect>,
    pub sounds: Vec<StateEffect>,
    pub on_entry: String,
    pub on_exit: String,
    /// Seconds over which animations cross-fade when entering the state.
    pub blend_transition: f64,
    pub blend_via_shortest_path: bool,
    pub extra: Extra,
}

impl State {
    pub fn new(name: &str) -> State {
        State {
            uuid: new_uuid(),
            name: name.into(),
            animations: Vec::new(),
            transitions: Vec::new(),
            particles: Vec::new(),
            sounds: Vec::new(),
            on_entry: String::new(),
            on_exit: String::new(),
            blend_transition: 0.0,
            blend_via_shortest_path: false,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationController {
    pub uuid: Uuid,
    pub name: String,
    /// UUID of the initial state; empty means the first state.
    pub initial_state: String,
    pub states: Vec<State>,
    pub extra: Extra,
}

impl AnimationController {
    pub fn new(name: &str) -> AnimationController {
        AnimationController {
            uuid: new_uuid(),
            name: name.into(),
            initial_state: String::new(),
            states: vec![State::new("default")],
            extra: Extra::new(),
        }
    }

    pub fn initial(&self) -> Option<&State> {
        self.states
            .iter()
            .find(|s| s.uuid.to_string() == self.initial_state)
            .or(self.states.first())
    }

    pub fn state(&self, uuid: &str) -> Option<&State> {
        self.states.iter().find(|s| s.uuid.to_string() == uuid)
    }
}

fn s(o: &mut Map<String, Value>, key: &str) -> String {
    match o.remove(key) {
        Some(Value::String(s)) => s,
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn uuid_of(o: &mut Map<String, Value>) -> Uuid {
    s(o, "uuid").parse().unwrap_or_else(|_| new_uuid())
}

fn effects(v: Option<Value>) -> Vec<StateEffect> {
    let Some(Value::Array(list)) = v else {
        return Vec::new();
    };
    list.into_iter()
        .filter_map(|e| match e {
            Value::Object(mut o) => Some(StateEffect {
                effect: s(&mut o, "effect"),
                locator: s(&mut o, "locator"),
                pre_effect_script: s(&mut o, "pre_effect_script"),
                bind_to_actor: o
                    .get("bind_to_actor")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            }),
            _ => None,
        })
        .collect()
}

fn effect_value(e: &StateEffect) -> Value {
    json!({
        "effect": e.effect,
        "locator": e.locator,
        "pre_effect_script": e.pre_effect_script,
        "bind_to_actor": e.bind_to_actor,
    })
}

fn parse_state(mut o: Map<String, Value>) -> State {
    let list = |o: &mut Map<String, Value>, key: &str| match o.remove(key) {
        Some(Value::Array(a)) => a
            .into_iter()
            .filter_map(|v| match v {
                Value::Object(m) => Some(m),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    State {
        uuid: uuid_of(&mut o),
        name: {
            let n = s(&mut o, "name");
            if n.is_empty() { "default".into() } else { n }
        },
        animations: list(&mut o, "animations")
            .into_iter()
            .map(|mut a| StateAnimation {
                uuid: uuid_of(&mut a),
                key: s(&mut a, "key"),
                animation: s(&mut a, "animation"),
                blend_value: s(&mut a, "blend_value"),
            })
            .collect(),
        transitions: list(&mut o, "transitions")
            .into_iter()
            .map(|mut t| Transition {
                uuid: uuid_of(&mut t),
                target: s(&mut t, "target"),
                condition: s(&mut t, "condition"),
            })
            .collect(),
        particles: effects(o.remove("particles")),
        sounds: effects(o.remove("sounds")),
        on_entry: s(&mut o, "on_entry"),
        on_exit: s(&mut o, "on_exit"),
        blend_transition: o
            .remove("blend_transition")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.0),
        blend_via_shortest_path: o
            .remove("blend_via_shortest_path")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        extra: o,
    }
}

fn state_value(st: &State) -> Value {
    let mut o = Map::new();
    o.insert("uuid".into(), json!(st.uuid.to_string()));
    o.insert("name".into(), json!(st.name));
    o.insert(
        "animations".into(),
        Value::Array(
            st.animations
                .iter()
                .map(|a| {
                    json!({"uuid": a.uuid.to_string(), "key": a.key, "animation": a.animation, "blend_value": a.blend_value})
                })
                .collect(),
        ),
    );
    o.insert(
        "transitions".into(),
        Value::Array(
            st.transitions
                .iter()
                .map(|t| json!({"uuid": t.uuid.to_string(), "target": t.target, "condition": t.condition}))
                .collect(),
        ),
    );
    o.insert(
        "sounds".into(),
        Value::Array(st.sounds.iter().map(effect_value).collect()),
    );
    o.insert(
        "particles".into(),
        Value::Array(st.particles.iter().map(effect_value).collect()),
    );
    o.insert("on_entry".into(), json!(st.on_entry));
    o.insert("on_exit".into(), json!(st.on_exit));
    o.insert("blend_transition".into(), json!(st.blend_transition));
    o.insert(
        "blend_via_shortest_path".into(),
        json!(st.blend_via_shortest_path),
    );
    for (k, v) in &st.extra {
        o.entry(k.clone()).or_insert_with(|| v.clone());
    }
    Value::Object(o)
}

/// The project's animation controllers.
pub fn load(project: &Project) -> Vec<AnimationController> {
    let Some(Value::Array(list)) = project.extra.get("animation_controllers") else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| v.as_object().cloned())
        .map(|mut o| {
            let states = match o.remove("states") {
                Some(Value::Array(a)) => a
                    .into_iter()
                    .filter_map(|v| match v {
                        Value::Object(m) => Some(parse_state(m)),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            AnimationController {
                uuid: uuid_of(&mut o),
                name: s(&mut o, "name"),
                initial_state: s(&mut o, "initial_state"),
                states,
                extra: {
                    o.remove("type");
                    o
                },
            }
        })
        .collect()
}

/// Writes the controllers back into the project (removing the key when empty).
pub fn store(project: &mut Project, controllers: &[AnimationController]) {
    if controllers.is_empty() {
        project.extra.remove("animation_controllers");
        return;
    }
    let list = controllers
        .iter()
        .map(|c| {
            let mut o = Map::new();
            o.insert("uuid".into(), json!(c.uuid.to_string()));
            o.insert("type".into(), json!("animation_controller"));
            o.insert("name".into(), json!(c.name));
            o.insert("initial_state".into(), json!(c.initial_state));
            for (k, v) in &c.extra {
                if k != "type" {
                    o.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            o.insert(
                "states".into(),
                Value::Array(c.states.iter().map(state_value).collect()),
            );
            Value::Object(o)
        })
        .collect();
    project
        .extra
        .insert("animation_controllers".into(), Value::Array(list));
}

fn script_lines(text: &str) -> Vec<Value> {
    text.lines()
        .filter(|l| !l.chars().all(|c| matches!(c, ' ' | '\t' | ';' | '.')))
        .map(|l| {
            let t = l.trim_end();
            if t.ends_with(';') || t.starts_with('/') {
                json!(t)
            } else {
                json!(format!("{t};"))
            }
        })
        .collect()
}

/// `AnimationControllerState.compileForBedrock`.
fn compile_state(controller: &AnimationController, st: &State) -> Value {
    let mut o = Map::new();
    if !st.animations.is_empty() {
        o.insert(
            "animations".into(),
            Value::Array(
                st.animations
                    .iter()
                    .map(|a| {
                        let blend = a.blend_value.trim();
                        if blend.is_empty() {
                            json!(a.key)
                        } else {
                            json!({ a.key.clone(): blend })
                        }
                    })
                    .collect(),
            ),
        );
    }
    for (key, text) in [("on_entry", &st.on_entry), ("on_exit", &st.on_exit)] {
        let lines = script_lines(text);
        if !lines.is_empty() {
            o.insert(key.into(), Value::Array(lines));
        }
    }
    if !st.particles.is_empty() {
        o.insert(
            "particle_effects".into(),
            Value::Array(
                st.particles
                    .iter()
                    .map(|p| {
                        let mut m = Map::new();
                        m.insert("effect".into(), json!(p.effect));
                        if !p.locator.is_empty() {
                            m.insert("locator".into(), json!(p.locator));
                        }
                        if !p.bind_to_actor {
                            m.insert("bind_to_actor".into(), json!(false));
                        }
                        if !p.pre_effect_script.is_empty() {
                            m.insert("pre_effect_script".into(), json!(p.pre_effect_script));
                        }
                        Value::Object(m)
                    })
                    .collect(),
            ),
        );
    }
    if !st.sounds.is_empty() {
        o.insert(
            "sound_effects".into(),
            Value::Array(
                st.sounds
                    .iter()
                    .map(|s| json!({"effect": s.effect}))
                    .collect(),
            ),
        );
    }
    if !st.transitions.is_empty() {
        o.insert(
            "transitions".into(),
            Value::Array(
                st.transitions
                    .iter()
                    .map(|t| {
                        let name = controller
                            .state(&t.target)
                            .map_or("missing_state", |s| s.name.as_str());
                        json!({ name: t.condition.replace('\n', "") })
                    })
                    .collect(),
            ),
        );
    }
    if st.blend_transition != 0.0 {
        o.insert("blend_transition".into(), json!(st.blend_transition));
        if st.blend_via_shortest_path {
            o.insert("blend_via_shortest_path".into(), json!(true));
        }
    }
    Value::Object(o)
}

/// `AnimationController.compileForBedrock`.
pub fn compile_controller(c: &AnimationController) -> Value {
    let mut o = Map::new();
    if c.states.is_empty() {
        return Value::Object(o);
    }
    if let Some(initial) = c.initial()
        && initial.name != "default"
    {
        o.insert("initial_state".into(), json!(initial.name));
    }
    let mut states = Map::new();
    for st in &c.states {
        states.insert(st.name.clone(), compile_state(c, st));
    }
    o.insert("states".into(), Value::Object(states));
    Value::Object(o)
}

/// All controllers as one `.animation_controllers.json` document.
pub fn compile(controllers: &[AnimationController]) -> String {
    let mut map = Map::new();
    for c in controllers {
        map.insert(c.name.clone(), compile_controller(c));
    }
    let root = json!({"format_version": "1.19.0", "animation_controllers": map});
    serde_json::to_string_pretty(&root).expect("JSON values always serialise")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_load_and_compile() {
        let mut p = Project::new("bedrock");
        let mut c = AnimationController::new("controller.animation.fox.move");
        let mut walk = State::new("walking");
        walk.animations.push(StateAnimation {
            uuid: new_uuid(),
            key: "walk".into(),
            animation: String::new(),
            blend_value: "q.modified_move_speed".into(),
        });
        walk.on_entry = "v.walking = 1".into();
        let walk_id = walk.uuid.to_string();
        let default_id = c.states[0].uuid.to_string();
        c.states[0].transitions.push(Transition {
            uuid: new_uuid(),
            target: walk_id,
            condition: "q.is_moving".into(),
        });
        walk.transitions.push(Transition {
            uuid: new_uuid(),
            target: default_id,
            condition: "!q.is_moving".into(),
        });
        walk.blend_transition = 0.2;
        c.states.push(walk);
        store(&mut p, std::slice::from_ref(&c));
        let back = load(&p);
        assert_eq!(back, vec![c.clone()]);

        let v: Value = serde_json::from_str(&compile(&back)).unwrap();
        let ctrl = &v["animation_controllers"]["controller.animation.fox.move"];
        assert!(ctrl.get("initial_state").is_none());
        assert_eq!(
            ctrl["states"]["default"]["transitions"],
            json!([{"walking": "q.is_moving"}])
        );
        assert_eq!(
            ctrl["states"]["walking"]["animations"],
            json!([{"walk": "q.modified_move_speed"}])
        );
        assert_eq!(
            ctrl["states"]["walking"]["on_entry"],
            json!(["v.walking = 1;"])
        );
        assert_eq!(ctrl["states"]["walking"]["blend_transition"], json!(0.2));
    }
}
