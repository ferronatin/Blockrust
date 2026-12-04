//! Sampling animations at a point in time, ported from Blockbench's
//! `BoneAnimator.interpolate` and `Keyframe.getLerp / getCatmullromLerp /
//! getBezierLerp`.

use bb_core::animation::{Animation, BonePose, Interpolation, Keyframe, Pose};
use bb_core::{Project, Uuid};

use crate::molang::{Context, Molang};

/// Keyframes closer than this are treated as "at" the time (`epsilon`).
const EPSILON: f64 = 1.0 / 1200.0;

/// Evaluates keyframes; keeps parsed Molang between calls.
#[derive(Default)]
pub struct Sampler {
    molang: Molang,
}

/// `THREE.SplineCurve` on one coordinate (uniform Catmull-Rom).
fn catmull_rom(t: f64, p0: f64, p1: f64, p2: f64, p3: f64) -> f64 {
    let v0 = (p2 - p0) * 0.5;
    let v1 = (p3 - p1) * 0.5;
    let t2 = t * t;
    let t3 = t * t2;
    (2.0 * p1 - 2.0 * p2 + v0 + v1) * t3 + (-3.0 * p1 + 3.0 * p2 - 2.0 * v0 - v1) * t2 + v0 * t + p1
}

fn spline_point(points: &[(f64, f64)], t: f64) -> (f64, f64) {
    let n = points.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let p = (n - 1) as f64 * t;
    let int = p.floor() as usize;
    let weight = p - int as f64;
    let at = |i: usize| points[i.min(n - 1)];
    let p0 = at(if int == 0 { int } else { int - 1 });
    let (p1, p2, p3) = (at(int), at(int + 1), at(int + 2));
    (
        catmull_rom(weight, p0.0, p1.0, p2.0, p3.0),
        catmull_rom(weight, p0.1, p1.1, p2.1, p3.1),
    )
}

fn cubic_bezier(t: f64, p: [(f64, f64); 4]) -> (f64, f64) {
    let k = 1.0 - t;
    let a = k * k * k;
    let b = 3.0 * k * k * t;
    let c = 3.0 * k * t * t;
    let d = t * t * t;
    (
        a * p[0].0 + b * p[1].0 + c * p[2].0 + d * p[3].0,
        a * p[0].1 + b * p[1].1 + c * p[2].1 + d * p[3].1,
    )
}

impl Sampler {
    /// Value of one axis of one data point (`Keyframe.calc`).
    pub fn calc(&mut self, kf: &Keyframe, axis: usize, data_point: usize, time: f64) -> f64 {
        let dp = data_point.min(kf.data_points.len().saturating_sub(1));
        let Some(point) = kf.data_points.get(dp) else {
            return 0.0;
        };
        let mut ctx = Context::with_anim_time(time);
        self.molang.eval(&point.values[axis], &mut ctx)
    }

    fn lerp(
        &mut self,
        before: &Keyframe,
        after: &Keyframe,
        axis: usize,
        alpha: f64,
        time: f64,
    ) -> f64 {
        let this_dp = usize::from(before.data_points.len() > 1 && before.time < after.time);
        let other_dp = usize::from(after.data_points.len() > 1 && before.time > after.time);
        let a = self.calc(before, axis, this_dp, time);
        let b = self.calc(after, axis, other_dp, time);
        a + (b - a) * alpha
    }

    #[allow(clippy::too_many_arguments)]
    fn catmull(
        &mut self,
        before_plus: Option<&Keyframe>,
        before: &Keyframe,
        after: &Keyframe,
        after_plus: Option<&Keyframe>,
        axis: usize,
        alpha: f64,
        time: f64,
    ) -> f64 {
        let mut pts = Vec::with_capacity(4);
        let use_before_plus = before_plus.filter(|_| before.data_points.len() == 1);
        let use_after_plus = after_plus.filter(|_| after.data_points.len() == 1);
        if let Some(k) = use_before_plus {
            pts.push((k.time, self.calc(k, axis, 1, time)));
        }
        pts.push((before.time, self.calc(before, axis, 1, time)));
        pts.push((after.time, self.calc(after, axis, 0, time)));
        if let Some(k) = use_after_plus {
            pts.push((k.time, self.calc(k, axis, 0, time)));
        }
        let t =
            (alpha + if use_before_plus.is_some() { 1.0 } else { 0.0 }) / (pts.len() - 1) as f64;
        spline_point(&pts, t).1
    }

    fn bezier(
        &mut self,
        before: &Keyframe,
        after: &Keyframe,
        axis: usize,
        alpha: f64,
        time: f64,
    ) -> f64 {
        let handle = |kf: &Keyframe, key: &str| {
            if kf.interpolation == Interpolation::Bezier {
                kf.bezier_handle(key)[axis]
            } else {
                0.0
            }
        };
        let vb = self.calc(before, axis, 1, time);
        let va = self.calc(after, axis, 0, time);
        let gap = after.time - before.time;
        let tb = handle(before, "bezier_right_time").clamp(0.0, gap);
        let ta = handle(after, "bezier_left_time").clamp(-gap, 0.0);
        let p = [
            (before.time, vb),
            (before.time + tb, vb + handle(before, "bezier_right_value")),
            (after.time + ta, va + handle(after, "bezier_left_value")),
            (after.time, va),
        ];
        let target = before.time + gap * alpha;
        // Like Blockbench: sample the curve and interpolate between the two
        // samples closest to the target time.
        let points: Vec<(f64, f64)> = (0..=200)
            .map(|i| cubic_bezier(i as f64 / 200.0, p))
            .collect();
        let mut sorted: Vec<&(f64, f64)> = points.iter().collect();
        sorted.sort_by(|a, b| (a.0 - target).abs().total_cmp(&(b.0 - target).abs()));
        let (c, s) = (sorted[0], sorted[1]);
        let t = if s.0 != c.0 {
            ((target - c.0) / (s.0 - c.0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        c.1 + (s.1 - c.1) * t
    }

    /// Interpolated `[x, y, z]` of a channel at `time`, or `None` without keyframes.
    pub fn channel(&mut self, keyframes: &[&Keyframe], time: f64) -> Option<[f64; 3]> {
        if keyframes.is_empty() {
            return None;
        }
        let mut before: Option<&Keyframe> = None;
        let mut after: Option<&Keyframe> = None;
        for kf in keyframes {
            if kf.time < time {
                if before.is_none_or(|b| kf.time > b.time) {
                    before = Some(kf);
                }
            } else if after.is_none_or(|a| kf.time < a.time) {
                after = Some(kf);
            }
        }
        let exact = |k: &Keyframe| (k.time - time).abs() < EPSILON;
        let single = match (before, after) {
            (Some(b), _) if exact(b) => Some(b),
            (_, Some(a)) if exact(a) => Some(a),
            (Some(b), _) if b.interpolation == Interpolation::Step => Some(b),
            (Some(b), None) => Some(b),
            (None, Some(a)) => Some(a),
            _ => None,
        };
        if let Some(kf) = single {
            let dp = if kf.time > time || exact(kf) {
                0
            } else {
                kf.data_points.len().saturating_sub(1)
            };
            return Some([0, 1, 2].map(|axis| self.calc(kf, axis, dp, time)));
        }
        let (before, after) = (before?, after?);
        let alpha = if after.time > before.time {
            (time - before.time) / (after.time - before.time)
        } else {
            0.0
        };
        use Interpolation::*;
        let value = if before.interpolation == Linear
            && matches!(after.interpolation, Linear | Step)
        {
            [0, 1, 2].map(|axis| self.lerp(before, after, axis, alpha, time))
        } else if before.interpolation == CatmullRom || after.interpolation == CatmullRom {
            let mut sorted: Vec<&Keyframe> = keyframes.to_vec();
            sorted.sort_by(|a, b| a.time.total_cmp(&b.time));
            let i = sorted
                .iter()
                .position(|k| std::ptr::eq(*k, before))
                .unwrap_or(0);
            let before_plus = i.checked_sub(1).and_then(|j| sorted.get(j)).copied();
            let after_plus = sorted.get(i + 2).copied();
            [0, 1, 2]
                .map(|axis| self.catmull(before_plus, before, after, after_plus, axis, alpha, time))
        } else {
            [0, 1, 2].map(|axis| self.bezier(before, after, axis, alpha, time))
        };
        Some(value)
    }

    /// Offsets of one bone at `time`.
    pub fn bone(&mut self, animation: &Animation, bone: Uuid, time: f64) -> Option<BonePose> {
        let animator = animation.animator(bone)?;
        let mut pose = BonePose::default();
        let mut any = false;
        for (channel, target) in [("rotation", 0), ("position", 1), ("scale", 2)] {
            let kfs: Vec<&Keyframe> = animator.channel(channel).collect();
            if let Some(v) = self.channel(&kfs, time) {
                any = true;
                match target {
                    0 => pose.rotation = v,
                    1 => pose.position = v,
                    _ => pose.scale = v,
                }
            }
        }
        any.then_some(pose)
    }

    /// Pose of every animated bone in the project at `time`, with inverse
    /// kinematics from null objects applied.
    pub fn pose(&mut self, project: &Project, animation: &Animation, time: f64) -> Pose {
        let mut pose = self.pose_without_ik(project, animation, time);
        crate::ik::apply(project, animation, time, self, &mut pose);
        pose
    }

    /// Pose from the keyframes alone.
    pub fn pose_without_ik(&mut self, project: &Project, animation: &Animation, time: f64) -> Pose {
        let mut pose = Pose::new();
        for g in &project.groups {
            if let Some(p) = self.bone(animation, g.uuid, time) {
                pose.insert(g.uuid, p);
            }
        }
        pose
    }
}

/// Time to display after `elapsed` seconds of playback, by loop mode.
/// Returns the time and whether playback should stop.
pub fn playback_time(animation: &Animation, time: f64) -> (f64, bool) {
    let length = if animation.length > 0.0 {
        animation.length
    } else {
        animation.max_keyframe_time()
    };
    if length <= 0.0 {
        return (0.0, false);
    }
    match animation.loop_mode.as_str() {
        "loop" => (time % length, false),
        "hold" => (time.min(length), false),
        _ => {
            if time >= length {
                (length, true)
            } else {
                (time, false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::animation::{DataPoint, Keyframe};

    fn kf(time: f64, v: f64, interp: Interpolation) -> Keyframe {
        let mut k = Keyframe::new("rotation", time, [v, 0.0, 0.0]);
        k.interpolation = interp;
        k
    }

    #[test]
    fn linear_between_keyframes() {
        let a = kf(0.0, 0.0, Interpolation::Linear);
        let b = kf(1.0, 90.0, Interpolation::Linear);
        let mut s = Sampler::default();
        let v = s.channel(&[&a, &b], 0.5).unwrap();
        assert!((v[0] - 45.0).abs() < 1e-9);
        // Before the first and after the last keyframe the value holds.
        assert_eq!(s.channel(&[&a, &b], 2.0).unwrap()[0], 90.0);
    }

    #[test]
    fn step_holds_previous_value() {
        let a = kf(0.0, 10.0, Interpolation::Step);
        let b = kf(1.0, 90.0, Interpolation::Linear);
        let mut s = Sampler::default();
        assert_eq!(s.channel(&[&a, &b], 0.9).unwrap()[0], 10.0);
        assert_eq!(s.channel(&[&a, &b], 1.0).unwrap()[0], 90.0);
    }

    #[test]
    fn catmullrom_passes_through_points_and_is_smooth() {
        let ks = [
            kf(0.0, 0.0, Interpolation::CatmullRom),
            kf(1.0, 10.0, Interpolation::CatmullRom),
            kf(2.0, 0.0, Interpolation::CatmullRom),
        ];
        let refs: Vec<&Keyframe> = ks.iter().collect();
        let mut s = Sampler::default();
        assert!((s.channel(&refs, 1.0).unwrap()[0] - 10.0).abs() < 1e-9);
        let mid = s.channel(&refs, 0.5).unwrap()[0];
        // Overshoots the straight line (5) towards the peak.
        assert!(mid > 5.0 && mid < 10.0, "{mid}");
    }

    #[test]
    fn bezier_with_default_handles_is_eased() {
        let a = kf(0.0, 0.0, Interpolation::Bezier);
        let b = kf(1.0, 100.0, Interpolation::Bezier);
        let mut s = Sampler::default();
        let v = s.channel(&[&a, &b], 0.5).unwrap()[0];
        assert!((v - 50.0).abs() < 1.0, "{v}");
        let early = s.channel(&[&a, &b], 0.1).unwrap()[0];
        assert!(early < 10.0, "eases in: {early}");
    }

    #[test]
    fn molang_values_use_anim_time() {
        let mut k = Keyframe::new("rotation", 0.0, [0.0; 3]);
        k.data_points[0] = DataPoint {
            values: [
                "math.sin(query.anim_time * 360) * 20".into(),
                "0".into(),
                "0".into(),
            ],
            numeric: [false; 3],
            extra: Default::default(),
        };
        let mut s = Sampler::default();
        let v = s.channel(&[&k], 0.25).unwrap();
        assert!((v[0] - 20.0).abs() < 1e-9);
    }

    #[test]
    fn pre_post_data_points() {
        let mut a = kf(0.0, 0.0, Interpolation::Linear);
        a.data_points.push(DataPoint::new([50.0, 0.0, 0.0]));
        let b = kf(1.0, 100.0, Interpolation::Linear);
        let mut s = Sampler::default();
        // Interpolation starts from the "post" value of the first keyframe.
        assert!((s.channel(&[&a, &b], 0.5).unwrap()[0] - 75.0).abs() < 1e-9);
    }

    #[test]
    fn loop_modes() {
        let mut a = Animation {
            length: 2.0,
            ..Default::default()
        };
        a.loop_mode = "loop".into();
        assert_eq!(playback_time(&a, 3.0), (1.0, false));
        a.loop_mode = "once".into();
        assert_eq!(playback_time(&a, 3.0), (2.0, true));
        a.loop_mode = "hold".into();
        assert_eq!(playback_time(&a, 3.0), (2.0, false));
    }
}
