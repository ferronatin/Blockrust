//! Bedrock animation files (`.animation.json`), ported from Blockbench's
//! `js/formats/bedrock/bedrock_animation.js` (`compileAnimation`) and
//! `Keyframe.compileBedrockKeyframe`.

use bb_core::Project;
use bb_core::animation::{Animation, Interpolation, Keyframe};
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
    tag.insert("bones".into(), Value::Object(bones));
    Value::Object(tag)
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
    fn helpers() {
        assert_eq!(timecode(1.0), "1.0");
        assert_eq!(timecode(0.041666666), "0.0417");
        assert_eq!(invert_molang("-5"), "5");
        assert_eq!(invert_molang("q.x"), "-(q.x)");
        assert_eq!(invert_molang("-q.x"), "q.x");
    }
}
