//! Bedrock animation files (`.animation.json`), ported from Blockbench's
//! `js/formats/bedrock/bedrock_animation.js` (`compileAnimation`) and
//! `Keyframe.compileBedrockKeyframe`.

use bb_core::Project;
use bb_core::animation::{Animation, DataPoint, Interpolation, Keyframe};
use serde_json::{Map, Value, json};

use crate::sample::Sampler;

/// `trimFloatNumber` + ".0" for whole seconds, as Bedrock timecodes.
fn timecode(t: f64) -> String {
    let r = (t * 10000.0).round() / 10000.0;
    let mut s = format!("{r}");
    if !s.contains('.') {
        s.push_str(".0");
    }
    s
}

/// `exportMolang`: numbers become JSON numbers, expressions stay strings.
fn export_molang(v: &str) -> Value {
    let t = v.trim();
    if t.is_empty() {
        return json!(0);
    }
    match t.parse::<f64>() {
        Ok(n) if n.fract() == 0.0 && n.abs() < 1e15 => json!(n as i64),
        Ok(n) => json!(n),
        Err(_) => json!(t),
    }
}

/// `invertMolang`: negates a number or wraps an expression.
fn invert_molang(v: &str) -> String {
    let t = v.trim();
    if t.is_empty() || t == "0" {
        return t.to_owned();
    }
    if let Ok(n) = t.parse::<f64>() {
        return bb_core::animation::format_number(-n);
    }
    if let Some(rest) = t.strip_prefix('-')
        && !rest.contains(['+', '-', '*', '/', '?', ':'])
    {
        return rest.trim().to_owned();
    }
    format!("-({t})")
}

/// Bedrock mirrors X: position X and rotation X/Y flip.
fn flipped(kf: &Keyframe, dp: usize) -> Value {
    let dp = dp.min(kf.data_points.len().saturating_sub(1));
    let Some(point) = kf.data_points.get(dp) else {
        return json!([0, 0, 0]);
    };
    let mut v = point.values.clone();
    match kf.channel.as_str() {
        "position" => v[0] = invert_molang(&v[0]),
        "rotation" => {
            v[0] = invert_molang(&v[0]);
            v[1] = invert_molang(&v[1]);
        }
        _ => {}
    }
    Value::Array(v.iter().map(|s| export_molang(s)).collect())
}

fn compile_keyframe(kf: &Keyframe, previous: Option<&Keyframe>) -> Value {
    if kf.interpolation == Interpolation::CatmullRom {
        let include_pre = previous.is_none_or(|p| p.interpolation != Interpolation::CatmullRom)
            && !(previous.is_none() && kf.time <= 0.0);
        let mut o = Map::new();
        if include_pre {
            o.insert("pre".into(), flipped(kf, 0));
        }
        o.insert("post".into(), flipped(kf, usize::from(include_pre)));
        o.insert("lerp_mode".into(), json!("catmullrom"));
        Value::Object(o)
    } else if kf.data_points.len() == 1 {
        match previous {
            Some(p) if p.interpolation == Interpolation::Step => {
                json!({"pre": flipped(p, 1), "post": flipped(kf, 0)})
            }
            _ => flipped(kf, 0),
        }
    } else {
        json!({"pre": flipped(kf, 0), "post": flipped(kf, 1)})
    }
}

pub fn compile_animation(project: &Project, animation: &Animation) -> Value {
    let mut tag = Map::new();
    if animation.loop_mode == "hold" {
        tag.insert("loop".into(), json!("hold_on_last_frame"));
    } else if animation.loop_mode == "loop" || animation.max_keyframe_time() == 0.0 {
        tag.insert("loop".into(), json!(true));
    }
    if animation.length > 0.0 {
        tag.insert(
            "animation_length".into(),
            json!((animation.length * 10000.0).round() / 10000.0),
        );
    }
    if animation.override_previous {
        tag.insert("override_previous_animation".into(), json!(true));
    }
    for key in [
        "anim_time_update",
        "blend_weight",
        "start_delay",
        "loop_delay",
    ] {
        if let Some(v) = animation
            .extra
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            tag.insert(key.into(), export_molang(v));
        }
    }
    let mut sampler = Sampler::default();
    let mut bones = Map::new();
    for (key, animator) in &animation.animators {
        if animator.kind != "bone" || animator.keyframes.is_empty() {
            // Null objects and effects are not bones.
            continue;
        }
        let name = bb_core::Uuid::parse_str(key)
            .ok()
            .and_then(|u| project.group(u))
            .map_or_else(|| animator.name.clone(), |g| g.name.clone());
        let mut bone = Map::new();
        for channel in ["rotation", "position", "scale"] {
            let mut kfs: Vec<&Keyframe> = animator.channel(channel).collect();
            if kfs.is_empty() {
                continue;
            }
            kfs.sort_by(|a, b| a.time.total_cmp(&b.time));
            let mut out = Map::new();
            for (i, kf) in kfs.iter().enumerate() {
                let previous = i.checked_sub(1).map(|j| kfs[j]);
                out.insert(timecode(kf.time), compile_keyframe(kf, previous));
                // Bedrock has no bezier curves: bake them into keyframes.
                if let Some(next) = kfs.get(i + 1)
                    && (kf.interpolation == Interpolation::Bezier
                        || next.interpolation == Interpolation::Bezier)
                {
                    let step = 1.0 / animation.snapping.max(1.0);
                    let mut t = kf.time + step;
                    while t < next.time - step / 2.0 {
                        let mut v = sampler.channel(&[kf, next], t).unwrap_or([0.0; 3]);
                        if channel != "scale" {
                            v[0] = -v[0];
                        }
                        if channel == "rotation" {
                            v[1] = -v[1];
                        }
                        let rounded = v.map(|x| (x * 10000.0).round() / 10000.0);
                        out.insert(timecode(animation.snap_time(t)), json!(rounded));
                        t += step;
                    }
                }
            }
            bone.insert(channel.into(), Value::Object(out));
        }
        bones.insert(name, Value::Object(bone));
    }
    // IK is not part of Bedrock: bake the rotation of driven bones per frame.
    let driven = crate::ik::driven_bones(project, animation);
    if !driven.is_empty() {
        let length = if animation.length > 0.0 {
            animation.length
        } else {
            animation.max_keyframe_time()
        };
        let step = 1.0 / animation.snapping.max(1.0);
        let frames = (length / step).round() as usize;
        let mut baked: Vec<Map<String, Value>> = vec![Map::new(); driven.len()];
        for f in 0..=frames {
            let t = f as f64 * step;
            let pose = sampler.pose(project, animation, t);
            for (i, bone) in driven.iter().enumerate() {
                let r = pose.get(bone).map_or([0.0; 3], |p| p.rotation);
                let v = [-r[0], -r[1], r[2]].map(|x| (x * 10000.0).round() / 10000.0);
                baked[i].insert(timecode(t), json!(v));
            }
        }
        for (bone, frames) in driven.iter().zip(baked) {
            let Some(group) = project.group(*bone) else {
                continue;
            };
            let entry = bones
                .entry(group.name.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Value::Object(b) = entry {
                b.insert("rotation".into(), Value::Object(frames));
            }
        }
    }
    tag.insert("bones".into(), Value::Object(bones));
    if let Some(effects) = animation.effects() {
        let mut kfs: Vec<&Keyframe> = effects.keyframes.iter().collect();
        kfs.sort_by(|a, b| a.time.total_cmp(&b.time));
        for (channel, key) in [
            ("sound", "sound_effects"),
            ("particle", "particle_effects"),
            ("timeline", "timeline"),
        ] {
            let mut out = Map::new();
            for kf in kfs.iter().filter(|k| k.channel == channel) {
                if let Some(v) = compile_effect_keyframe(kf) {
                    out.insert(timecode(kf.time), v);
                }
            }
            if !out.is_empty() {
                tag.insert(key.into(), Value::Object(out));
            }
        }
    }
    Value::Object(tag)
}

/// `compileBedrockKeyframe` for effect channels.
fn compile_effect_keyframe(kf: &Keyframe) -> Option<Value> {
    let blank = |s: &str| {
        s.chars()
            .all(|c| matches!(c, '\n' | ' ' | '\t' | ';' | '.'))
    };
    let mut list: Vec<Value> = Vec::new();
    if kf.channel == "timeline" {
        for dp in &kf.data_points {
            for line in dp.field("script").lines() {
                if blank(line) {
                    continue;
                }
                let t = line.trim_end();
                let line = if t.ends_with(';') || t.starts_with('/') {
                    t.to_owned()
                } else {
                    format!("{t};")
                };
                list.push(json!(line));
            }
        }
    } else {
        for dp in &kf.data_points {
            let effect = dp.field("effect");
            if effect.is_empty() {
                continue;
            }
            let mut o = Map::new();
            o.insert("effect".into(), json!(effect));
            if kf.channel == "particle" {
                let locator = dp.field("locator");
                if !locator.is_empty() {
                    o.insert("locator".into(), json!(locator));
                }
                if dp.extra.get("bind_to_actor") == Some(&json!(false)) {
                    o.insert("bind_to_actor".into(), json!(false));
                }
                let script = dp.field("script").trim();
                if !blank(script) {
                    let script = if script.ends_with(';') {
                        script.to_owned()
                    } else {
                        format!("{script};")
                    };
                    o.insert("pre_effect_script".into(), json!(script));
                }
            }
            list.push(Value::Object(o));
        }
    }
    match list.len() {
        0 => None,
        1 => list.pop(),
        _ => Some(Value::Array(list)),
    }
}

/// `multilinify`: one statement per line.
fn multilinify(v: &Value) -> Option<String> {
    let s = match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(i) = rest.find(';') {
        out.push_str(&rest[..=i]);
        rest = rest[i + 1..].trim_start();
        if !rest.is_empty() {
            out.push('\n');
        }
    }
    out.push_str(rest);
    Some(out)
}

fn molang_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0);
            bb_core::animation::format_number(f)
        }
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        _ => "0".into(),
    }
}

/// `getKeyframeDataPoints`: Bedrock values to data points, undoing the X mirror.
fn data_points(source: &Value, channel: &str) -> Vec<DataPoint> {
    match source {
        Value::Array(a) => {
            let mut values: [String; 3] =
                [0, 1, 2].map(|i| a.get(i).map(molang_string).unwrap_or_else(|| "0".into()));
            let numeric = [0, 1, 2].map(|i| a.get(i).is_some_and(Value::is_number));
            if channel == "position" {
                values[0] = invert_molang(&values[0]);
            }
            if channel == "rotation" {
                values[0] = invert_molang(&values[0]);
                values[1] = invert_molang(&values[1]);
            }
            vec![DataPoint {
                values,
                numeric,
                extra: Default::default(),
            }]
        }
        Value::Number(_) | Value::String(_) => {
            let v = molang_string(source);
            vec![DataPoint {
                values: [v.clone(), v.clone(), v],
                numeric: [source.is_number(); 3],
                extra: Default::default(),
            }]
        }
        Value::Object(o) => {
            let mut points = Vec::new();
            if let Some(pre) = o.get("pre") {
                points.extend(data_points(pre, channel).into_iter().take(1));
            }
            if let Some(post) = o.get("post")
                && !(o.get("pre").is_some_and(Value::is_array)
                    && post.is_array()
                    && o.get("pre") == Some(post))
            {
                points.extend(data_points(post, channel).into_iter().take(1));
            }
            points
        }
        _ => Vec::new(),
    }
}

fn keyframe_from(channel: &str, time: f64, source: &Value) -> Option<Keyframe> {
    let points = data_points(source, channel);
    if points.is_empty() {
        return None;
    }
    let mut kf = Keyframe::new(channel, time, [0.0; 3]);
    kf.data_points = points;
    if let Some(mode) = source.get("lerp_mode").and_then(Value::as_str) {
        kf.interpolation = Interpolation::from_name(mode);
    }
    Some(kf)
}

fn as_list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Array(a) => a.iter().collect(),
        other => vec![other],
    }
}

/// Reads a Bedrock `.animation.json` document (`loadFile`). Bones are
/// matched to the project's groups by name (case-insensitive); animators
/// of unknown bones are kept under a fresh UUID so nothing is lost.
pub fn parse(project: &Project, text: &str) -> Result<Vec<Animation>, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Some(anims) = root.get("animations").and_then(Value::as_object) else {
        return Err("no \"animations\" object in the file".into());
    };
    let mut result = Vec::new();
    for (name, a) in anims {
        let mut animation = Animation {
            name: name.clone(),
            loop_mode: match a.get("loop") {
                Some(Value::String(s)) if s == "hold_on_last_frame" => "hold".into(),
                Some(Value::Bool(true)) => "loop".into(),
                Some(Value::String(s)) if s == "true" => "loop".into(),
                _ => "once".into(),
            },
            override_previous: a
                .get("override_previous_animation")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            length: a
                .get("animation_length")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            ..Default::default()
        };
        for key in [
            "anim_time_update",
            "blend_weight",
            "start_delay",
            "loop_delay",
        ] {
            if let Some(v) = a.get(key).and_then(multilinify) {
                animation.extra.insert(key.into(), json!(v));
            }
        }
        if let Some(bones) = a.get("bones").and_then(Value::as_object) {
            for (bone_name, b) in bones {
                let lower = bone_name.to_lowercase();
                let uuid = project
                    .groups
                    .iter()
                    .find(|g| g.name.to_lowercase() == lower)
                    .map_or_else(bb_core::new_uuid, |g| g.uuid);
                let animator = animation.animator_mut(uuid, bone_name);
                let Some(channels) = b.as_object() else {
                    continue;
                };
                for channel in ["rotation", "position", "scale"] {
                    let Some(c) = channels.get(channel) else {
                        continue;
                    };
                    let mut kfs = Vec::new();
                    let single = !c.is_object() || c.get("post").is_some();
                    if single {
                        kfs.extend(keyframe_from(channel, 0.0, c));
                    } else if let Some(map) = c.as_object() {
                        for (stamp, v) in map {
                            if let Ok(t) = stamp.trim().parse::<f64>() {
                                kfs.extend(keyframe_from(channel, t, v));
                            }
                        }
                    }
                    // Pre/post pairs that repeat the previous value become step keyframes.
                    kfs.sort_by(|a, b| a.time.total_cmp(&b.time));
                    let mut last_was_step = false;
                    for i in 0..kfs.len() {
                        let (head, tail) = kfs.split_at_mut(i + 1);
                        let kf = &mut head[i];
                        match tail.first_mut() {
                            Some(next)
                                if next.data_points.len() == 2
                                    && kf.data_points.last().map(|d| &d.values)
                                        == Some(&next.data_points[0].values) =>
                            {
                                next.data_points.remove(0);
                                kf.interpolation = Interpolation::Step;
                                last_was_step = true;
                            }
                            None if last_was_step => kf.interpolation = Interpolation::Step,
                            _ => {}
                        }
                    }
                    animator.keyframes.extend(kfs);
                }
            }
        }
        let stamps = |key: &str| -> Vec<(f64, &Value)> {
            a.get(key)
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| k.trim().parse::<f64>().ok().map(|t| (t, v)))
                        .collect()
                })
                .unwrap_or_default()
        };
        for (time, v) in stamps("sound_effects") {
            let points: Vec<DataPoint> = as_list(v)
                .into_iter()
                .filter_map(|s| s.as_object())
                .map(|s| {
                    let mut dp = DataPoint::effect(&[]);
                    dp.extra = s.clone();
                    dp
                })
                .collect();
            if !points.is_empty() {
                let mut kf = Keyframe::effect("sound", time, points[0].clone());
                kf.data_points = points;
                animation.effects_mut().keyframes.push(kf);
            }
        }
        for (time, v) in stamps("particle_effects") {
            let points: Vec<DataPoint> = as_list(v)
                .into_iter()
                .filter_map(|s| s.as_object())
                .map(|s| {
                    let mut dp = DataPoint::effect(&[]);
                    dp.extra = s.clone();
                    if let Some(script) = dp.extra.remove("pre_effect_script") {
                        dp.extra.insert("script".into(), script);
                    }
                    dp
                })
                .collect();
            if !points.is_empty() {
                let mut kf = Keyframe::effect("particle", time, points[0].clone());
                kf.data_points = points;
                animation.effects_mut().keyframes.push(kf);
            }
        }
        for (time, v) in stamps("timeline") {
            let script = match v {
                Value::Array(lines) => lines
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                Value::String(s) => s.clone(),
                _ => continue,
            };
            animation.effects_mut().keyframes.push(Keyframe::effect(
                "timeline",
                time,
                DataPoint::effect(&[("script", &script)]),
            ));
        }
        // `calculateSnappingFromKeyframes`: the lowest common frame rate.
        let times: Vec<f64> = animation
            .animators
            .iter()
            .flat_map(|(_, an)| an.keyframes.iter().map(|k| k.time))
            .collect();
        animation.snapping = [20.0, 24.0, 25.0, 30.0, 60.0, 10.0, 100.0]
            .into_iter()
            .find(|fps| {
                times
                    .iter()
                    .all(|t| ((t * fps) - (t * fps).round()).abs() < 1e-3)
            })
            .unwrap_or(24.0);
        result.push(animation);
    }
    Ok(result)
}

/// All animations of the project as one `.animation.json` document.
pub fn compile(project: &Project) -> String {
    let mut animations = Map::new();
    for a in &project.animations {
        animations.insert(a.name.clone(), compile_animation(project, a));
    }
    let root = json!({"format_version": "1.8.0", "animations": animations});
    serde_json::to_string_pretty(&root).expect("JSON values always serialise")
}

/// Reads a Bedrock `.animation_controllers.json` document. State
/// animations are linked to the project's animations whose name equals
/// the key or ends with `.key`.
pub fn parse_controllers(
    project: &Project,
    text: &str,
) -> Result<Vec<bb_core::controller::AnimationController>, String> {
    use bb_core::controller::{
        AnimationController, State, StateAnimation, StateEffect, Transition,
    };
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Some(map) = root.get("animation_controllers").and_then(Value::as_object) else {
        return Err("no \"animation_controllers\" object in the file".into());
    };
    let lines = |v: Option<&Value>| -> String {
        match v {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            Some(Value::String(s)) => s.clone(),
            _ => String::new(),
        }
    };
    let effects = |v: Option<&Value>| -> Vec<StateEffect> {
        v.map(as_list)
            .unwrap_or_default()
            .into_iter()
            .filter_map(Value::as_object)
            .map(|o| StateEffect {
                effect: o.get("effect").and_then(Value::as_str).unwrap_or("").into(),
                locator: o
                    .get("locator")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                pre_effect_script: o
                    .get("pre_effect_script")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                bind_to_actor: o
                    .get("bind_to_actor")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            })
            .collect()
    };
    let mut out = Vec::new();
    for (name, c) in map {
        let mut controller = AnimationController::new(name);
        controller.states.clear();
        let mut pending_transitions: Vec<(usize, String, String)> = Vec::new();
        if let Some(states) = c.get("states").and_then(Value::as_object) {
            for (state_name, st) in states {
                let mut state = State::new(state_name);
                for a in st.get("animations").map(as_list).unwrap_or_default() {
                    let (key, blend) = match a {
                        Value::String(k) => (k.clone(), String::new()),
                        Value::Object(o) => match o.iter().next() {
                            Some((k, v)) => (k.clone(), molang_string(v)),
                            None => continue,
                        },
                        _ => continue,
                    };
                    let suffix = format!(".{key}");
                    let animation = project
                        .animations
                        .iter()
                        .find(|x| x.name == key || x.name.ends_with(&suffix))
                        .map(|x| x.uuid.to_string())
                        .unwrap_or_default();
                    state.animations.push(StateAnimation {
                        uuid: bb_core::new_uuid(),
                        key,
                        animation,
                        blend_value: blend,
                    });
                }
                for t in st.get("transitions").map(as_list).unwrap_or_default() {
                    if let Some(o) = t.as_object() {
                        for (target, cond) in o {
                            pending_transitions.push((
                                controller.states.len(),
                                target.clone(),
                                molang_string(cond),
                            ));
                        }
                    }
                }
                state.on_entry = lines(st.get("on_entry"));
                state.on_exit = lines(st.get("on_exit"));
                state.particles = effects(st.get("particle_effects"));
                state.sounds = effects(st.get("sound_effects"));
                state.blend_transition = match st.get("blend_transition") {
                    Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                    Some(Value::Object(curve)) => curve
                        .keys()
                        .filter_map(|k| k.parse::<f64>().ok())
                        .fold(0.0, f64::max),
                    _ => 0.0,
                };
                state.blend_via_shortest_path = st
                    .get("blend_via_shortest_path")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                controller.states.push(state);
            }
        }
        for (from, target, condition) in pending_transitions {
            let Some(to) = controller.states.iter().find(|s| s.name == target) else {
                continue;
            };
            let target = to.uuid.to_string();
            controller.states[from].transitions.push(Transition {
                uuid: bb_core::new_uuid(),
                target,
                condition,
            });
        }
        if let Some(initial) = c.get("initial_state").and_then(Value::as_str)
            && let Some(st) = controller.states.iter().find(|s| s.name == initial)
        {
            controller.initial_state = st.uuid.to_string();
        }
        out.push(controller);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::Group;

    #[test]
    fn exports_bones_with_mirrored_axes() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                name: "arm".into(),
                ..Default::default()
            },
            None,
        );
        let mut a = Animation {
            name: "animation.test.wave".into(),
            loop_mode: "loop".into(),
            length: 1.0,
            ..Default::default()
        };
        let an = a.animator_mut(g, "arm");
        an.keyframes
            .push(Keyframe::new("rotation", 0.0, [10.0, 20.0, 30.0]));
        an.keyframes
            .push(Keyframe::new("position", 0.5, [1.0, 2.0, 3.0]));
        let mut molang = Keyframe::new("rotation", 1.0, [0.0; 3]);
        molang.data_points[0].values[0] = "math.sin(q.anim_time*360)*20".into();
        an.keyframes.push(molang);
        p.animations.push(a);

        let v: Value = serde_json::from_str(&compile(&p)).unwrap();
        let anim = &v["animations"]["animation.test.wave"];
        assert_eq!(anim["loop"], true);
        assert_eq!(anim["animation_length"], 1.0);
        let bone = &anim["bones"]["arm"];
        assert_eq!(bone["rotation"]["0.0"], json!([-10, -20, 30]));
        assert_eq!(
            bone["rotation"]["1.0"][0],
            "-(math.sin(q.anim_time*360)*20)"
        );
        assert_eq!(bone["position"]["0.5"], json!([-1, 2, 3]));
    }

    #[test]
    fn import_round_trips_export() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                name: "Arm".into(),
                ..Default::default()
            },
            None,
        );
        let mut a = Animation {
            name: "animation.test.walk".into(),
            loop_mode: "loop".into(),
            length: 1.0,
            ..Default::default()
        };
        let an = a.animator_mut(g, "Arm");
        an.keyframes
            .push(Keyframe::new("rotation", 0.0, [10.0, 20.0, 30.0]));
        let mut c = Keyframe::new("rotation", 0.5, [-5.0, 0.0, 0.0]);
        c.interpolation = Interpolation::CatmullRom;
        an.keyframes.push(c);
        let mut step = Keyframe::new("position", 0.25, [1.0, 0.0, 0.0]);
        step.interpolation = Interpolation::Step;
        an.keyframes.push(step);
        an.keyframes
            .push(Keyframe::new("position", 0.75, [4.0, 0.0, 0.0]));
        a.effects_mut().keyframes.push(Keyframe::effect(
            "sound",
            0.5,
            DataPoint::effect(&[("effect", "step")]),
        ));
        a.effects_mut().keyframes.push(Keyframe::effect(
            "timeline",
            0.0,
            DataPoint::effect(&[("script", "v.x = 1")]),
        ));
        p.animations.push(a);

        let text = compile(&p);
        let v: Value = serde_json::from_str(&text).unwrap();
        let anim = &v["animations"]["animation.test.walk"];
        assert_eq!(anim["sound_effects"]["0.5"], json!({"effect": "step"}));
        assert_eq!(anim["timeline"]["0.0"], json!("v.x = 1;"));

        let back = parse(&p, &text).unwrap();
        assert_eq!(back.len(), 1);
        let b = &back[0];
        assert_eq!(b.loop_mode, "loop");
        assert_eq!(b.length, 1.0);
        let arm = b.animator(g).expect("matched by name");
        let rot: Vec<&Keyframe> = arm.channel("rotation").collect();
        assert_eq!(
            rot[0].data_points[0].values,
            ["10", "20", "30"].map(String::from)
        );
        assert_eq!(rot[1].interpolation, Interpolation::CatmullRom);
        let pos: Vec<&Keyframe> = arm.channel("position").collect();
        assert_eq!(pos[0].interpolation, Interpolation::Step);
        assert_eq!(pos[1].data_points.len(), 1);
        let mut s = Sampler::default();
        let refs: Vec<&Keyframe> = pos.clone();
        assert_eq!(s.channel(&refs, 0.5).unwrap()[0], 1.0);
        let fx = b.effects().unwrap();
        assert_eq!(fx.keyframes.len(), 2);
        assert!(
            fx.keyframes
                .iter()
                .any(|k| k.data_points[0].field("effect") == "step")
        );
    }

    #[test]
    fn controllers_round_trip() {
        use bb_core::controller;
        let text = r#"{"format_version":"1.19.0","animation_controllers":{
            "controller.animation.fox.move":{"initial_state":"idle","states":{
              "idle":{"animations":["idle"],"transitions":[{"walk":"q.is_moving"}]},
              "walk":{"animations":[{"walk":"q.modified_move_speed"}],
                      "transitions":[{"idle":"!q.is_moving"}],"on_entry":["v.a = 1;"],
                      "blend_transition":0.25}}}}}"#;
        let mut p = Project::new("bedrock");
        p.animations.push(Animation {
            name: "animation.fox.walk".into(),
            ..Default::default()
        });
        let list = parse_controllers(&p, text).unwrap();
        assert_eq!(list.len(), 1);
        let c = &list[0];
        assert_eq!(c.initial().unwrap().name, "idle");
        let walk = &c.states[1];
        assert_eq!(
            walk.animations[0].animation,
            p.animations[0].uuid.to_string()
        );
        assert_eq!(walk.blend_transition, 0.25);
        let again: Value = serde_json::from_str(&controller::compile(&list)).unwrap();
        let src: Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            again["animation_controllers"]["controller.animation.fox.move"],
            src["animation_controllers"]["controller.animation.fox.move"]
        );
    }

    #[test]
    fn helpers() {
        assert_eq!(timecode(1.0), "1.0");
        assert_eq!(timecode(0.041666666), "0.0417");
        assert_eq!(invert_molang("-5"), "5");
        assert_eq!(invert_molang("q.x"), "-(q.x)");
        assert_eq!(invert_molang("-q.x"), "q.x");
    }
}
