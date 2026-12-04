//! Animations, ported from Blockbench's `js/animations/animation.js` and
//! `keyframe.js` (as stored in a `.bbmodel` file).
//!
//! Values are kept as Molang strings, exactly as Blockbench stores them;
//! `bb-anim` evaluates them.

use std::collections::HashMap;

use crate::{Extra, Uuid, new_uuid};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Interpolation {
    #[default]
    Linear,
    CatmullRom,
    Bezier,
    Step,
}

impl Interpolation {
    pub const ALL: [Interpolation; 4] = [
        Interpolation::Linear,
        Interpolation::CatmullRom,
        Interpolation::Bezier,
        Interpolation::Step,
    ];

    pub fn from_name(name: &str) -> Interpolation {
        match name {
            "catmullrom" => Interpolation::CatmullRom,
            "bezier" => Interpolation::Bezier,
            "step" => Interpolation::Step,
            _ => Interpolation::Linear,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Interpolation::Linear => "linear",
            Interpolation::CatmullRom => "catmullrom",
            Interpolation::Bezier => "bezier",
            Interpolation::Step => "step",
        }
    }
}

/// One `{x, y, z}` value of a keyframe. A keyframe has one data point, or
/// two when the value jumps (`pre` and `post`).
#[derive(Clone, Debug, PartialEq)]
pub struct DataPoint {
    pub values: [String; 3],
    /// The axis was a JSON number in the file (written back as a number).
    pub numeric: [bool; 3],
    pub extra: Extra,
}

impl DataPoint {
    /// A data point of an effect keyframe: `effect`, `locator`, `script`,
    /// `file`, ... stored as strings (empty ones are left out).
    pub fn effect(fields: &[(&str, &str)]) -> DataPoint {
        let mut extra = Extra::new();
        for (k, v) in fields {
            if !v.is_empty() {
                extra.insert((*k).into(), serde_json::Value::String((*v).into()));
            }
        }
        DataPoint {
            values: Default::default(),
            numeric: [false; 3],
            extra,
        }
    }

    /// A string field of an effect data point.
    pub fn field(&self, key: &str) -> &str {
        self.extra.get(key).and_then(|v| v.as_str()).unwrap_or("")
    }

    pub fn set_field(&mut self, key: &str, value: &str) {
        if value.is_empty() {
            self.extra.remove(key);
        } else {
            self.extra
                .insert(key.into(), serde_json::Value::String(value.into()));
        }
    }

    pub fn new(values: [f64; 3]) -> DataPoint {
        DataPoint {
            values: values.map(format_number),
            numeric: [false; 3],
            extra: Extra::new(),
        }
    }
}

/// Formats a number the way Blockbench stores keyframe values
/// (`Math.roundTo(value, 10).toString()`).
pub fn format_number(v: f64) -> String {
    let r = (v * 1e10).round() / 1e10;
    if r == 0.0 {
        return "0".into();
    }
    let s = format!("{r}");
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    pub uuid: Uuid,
    /// `rotation`, `position`, `scale` (transform channels) or effect channels.
    pub channel: String,
    pub time: f64,
    pub data_points: Vec<DataPoint>,
    pub interpolation: Interpolation,
    pub extra: Extra,
}

impl Keyframe {
    pub fn new(channel: &str, time: f64, values: [f64; 3]) -> Keyframe {
        Keyframe {
            uuid: new_uuid(),
            channel: channel.into(),
            time,
            data_points: vec![DataPoint::new(values)],
            interpolation: Interpolation::Linear,
            extra: Extra::new(),
        }
    }

    /// An effect keyframe (`sound`, `particle` or `timeline`) with one data point.
    pub fn effect(channel: &str, time: f64, point: DataPoint) -> Keyframe {
        Keyframe {
            uuid: new_uuid(),
            channel: channel.into(),
            time,
            data_points: vec![point],
            interpolation: Interpolation::Linear,
            extra: Extra::new(),
        }
    }

    pub fn is_transform(&self) -> bool {
        matches!(self.channel.as_str(), "rotation" | "position" | "scale")
    }

    /// Bezier handle `[x, y, z]` stored under `key` (e.g. `bezier_right_time`).
    pub fn bezier_handle(&self, key: &str) -> [f64; 3] {
        let default = if key.ends_with("_time") {
            if key.contains("left") {
                [-0.1; 3]
            } else {
                [0.1; 3]
            }
        } else {
            [0.0; 3]
        };
        match self.extra.get(key).and_then(|v| v.as_array()) {
            Some(a) => [0, 1, 2].map(|i| a.get(i).and_then(|v| v.as_f64()).unwrap_or(default[i])),
            None => default,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animator {
    pub name: String,
    /// `bone` for groups, `effect` for sounds/particles, others kept as-is.
    pub kind: String,
    pub keyframes: Vec<Keyframe>,
    pub extra: Extra,
}

impl Animator {
    pub fn bone(name: &str) -> Animator {
        Animator {
            name: name.into(),
            kind: "bone".into(),
            keyframes: Vec::new(),
            extra: Extra::new(),
        }
    }

    pub fn channel<'a>(&'a self, channel: &'a str) -> impl Iterator<Item = &'a Keyframe> + 'a {
        self.keyframes.iter().filter(move |k| k.channel == channel)
    }
}

/// `once`, `hold` or `loop`.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub uuid: Uuid,
    pub name: String,
    pub loop_mode: String,
    pub length: f64,
    /// Frames per second the timeline snaps to.
    pub snapping: f64,
    pub override_previous: bool,
    /// Animators by the UUID of the node they animate (or `effects`), in file order.
    pub animators: Vec<(String, Animator)>,
    pub extra: Extra,
}

impl Default for Animation {
    fn default() -> Self {
        Animation {
            uuid: new_uuid(),
            name: "animation.model.new".into(),
            loop_mode: "once".into(),
            length: 1.0,
            snapping: 24.0,
            override_previous: false,
            animators: Vec::new(),
            extra: Extra::new(),
        }
    }
}

impl Animation {
    pub fn animator(&self, node: Uuid) -> Option<&Animator> {
        let key = node.to_string();
        self.animators
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, a)| a)
    }

    /// The animator for a group, created when missing.
    pub fn animator_mut(&mut self, node: Uuid, name: &str) -> &mut Animator {
        let key = node.to_string();
        if let Some(i) = self.animators.iter().position(|(k, _)| *k == key) {
            return &mut self.animators[i].1;
        }
        self.animators.push((key, Animator::bone(name)));
        &mut self.animators.last_mut().expect("just pushed").1
    }

    /// The effects animator (sounds, particles, timeline scripts), created
    /// when missing. Blockbench stores it under the key `effects`.
    pub fn effects_mut(&mut self) -> &mut Animator {
        if let Some(i) = self.animators.iter().position(|(k, _)| k == "effects") {
            return &mut self.animators[i].1;
        }
        self.animators.push((
            "effects".into(),
            Animator {
                name: "Effects".into(),
                kind: "effect".into(),
                keyframes: Vec::new(),
                extra: Extra::new(),
            },
        ));
        &mut self.animators.last_mut().expect("just pushed").1
    }

    pub fn effects(&self) -> Option<&Animator> {
        self.animators
            .iter()
            .find(|(k, _)| k == "effects")
            .map(|(_, a)| a)
    }

    /// End of the last keyframe (`getMaxLength`).
    pub fn max_keyframe_time(&self) -> f64 {
        self.animators
            .iter()
            .flat_map(|(_, a)| a.keyframes.iter().map(|k| k.time))
            .fold(0.0, f64::max)
    }

    /// Snaps a time to the animation's frame grid.
    pub fn snap_time(&self, time: f64) -> f64 {
        let fps = if self.snapping > 0.0 {
            self.snapping
        } else {
            24.0
        };
        ((time * fps).round() / fps).max(0.0)
    }
}

/// Offsets an animation applies to one bone at a point in time, added to
/// the bone's rest transform (`displayRotation/Position/Scale`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BonePose {
    /// Degrees, added to the bone rotation.
    pub rotation: [f64; 3],
    /// Units, added to the bone position.
    pub position: [f64; 3],
    /// Multiplied with the bone scale.
    pub scale: [f64; 3],
}

impl Default for BonePose {
    fn default() -> Self {
        BonePose {
            rotation: [0.0; 3],
            position: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

/// Pose of every animated bone.
pub type Pose = HashMap<Uuid, BonePose>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_like_blockbench() {
        assert_eq!(format_number(1.0), "1");
        assert_eq!(format_number(-22.5), "-22.5");
        assert_eq!(format_number(0.1 + 0.2), "0.3");
        assert_eq!(format_number(-0.0), "0");
    }

    #[test]
    fn snapping() {
        let a = Animation::default();
        assert!((a.snap_time(0.51) - 12.0 / 24.0).abs() < 1e-9);
    }
}
