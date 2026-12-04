//! Previewing animation controllers: the state machine of Blockbench's
//! `AnimationController.updatePreview`, with cross-fading between states.

use bb_core::animation::{BonePose, Pose};
use bb_core::controller::{AnimationController, State};
use bb_core::{Project, Uuid};

use crate::molang::{Context, Molang};
use crate::sample::{Sampler, playback_time};

/// Running state of one controller preview.
#[derive(Clone, Debug, Default)]
pub struct ControllerPreview {
    /// UUID of the active state.
    pub state: String,
    /// Seconds since the active state was entered.
    pub state_time: f64,
    /// The state that was left, and its time when it was left, while blending.
    pub previous: Option<(String, f64)>,
    /// Variables set by `on_entry` / `on_exit` scripts.
    pub variables: std::collections::HashMap<String, f64>,
}

/// Placeholder values (`animation_variable_placeholders`): one
/// `name = expression` per line, e.g. `q.is_moving = 1`.
pub fn placeholder_context(placeholders: &str, time: f64, molang: &mut Molang) -> Context {
    let mut ctx = Context::with_anim_time(time);
    for line in placeholders.lines() {
        let Some((name, expr)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.starts_with("//") {
            continue;
        }
        let expr = expr.trim();
        // `slider('x')` / `toggle('x')` come from Blockbench's UI widgets: 0 here.
        let value = if expr.starts_with("slider") || expr.starts_with("toggle") {
            0.0
        } else {
            molang.eval(expr, &mut ctx)
        };
        let full = expand(name);
        if full.starts_with("variable.") {
            ctx.variables.insert(full, value);
        } else {
            ctx.queries.insert(full, value);
        }
    }
    ctx
}

fn expand(name: &str) -> String {
    let lower = name.to_lowercase();
    for (short, long) in [
        ("q.", "query."),
        ("v.", "variable."),
        ("t.", "temp."),
        ("c.", "context."),
    ] {
        if let Some(rest) = lower.strip_prefix(short) {
            return format!("{long}{rest}");
        }
    }
    lower
}

fn state_animations<'a>(
    project: &'a Project,
    state: &'a State,
) -> impl Iterator<Item = (&'a bb_core::Animation, &'a str)> + 'a {
    state.animations.iter().filter_map(|a| {
        let anim = project
            .animations
            .iter()
            .find(|x| x.uuid.to_string() == a.animation)?;
        Some((anim, a.blend_value.as_str()))
    })
}

impl ControllerPreview {
    pub fn new(controller: &AnimationController) -> ControllerPreview {
        ControllerPreview {
            state: controller
                .initial()
                .map(|s| s.uuid.to_string())
                .unwrap_or_default(),
            ..Default::default()
        }
    }

    fn context(&self, placeholders: &str, molang: &mut Molang) -> Context {
        let mut ctx = placeholder_context(placeholders, self.state_time, molang);
        ctx.queries
            .insert("query.state_time".into(), self.state_time);
        for (k, v) in &self.variables {
            ctx.variables.insert(k.clone(), *v);
        }
        ctx
    }

    /// Advances the preview by `dt` seconds and follows the first
    /// transition whose condition is true. Returns the new state's name
    /// when a transition happened.
    pub fn step(
        &mut self,
        project: &Project,
        controller: &AnimationController,
        placeholders: &str,
        dt: f64,
        molang: &mut Molang,
    ) -> Option<String> {
        if controller.state(&self.state).is_none() {
            *self = ControllerPreview::new(controller);
        }
        let state = controller.state(&self.state)?.clone();
        self.state_time += dt;
        if let Some((_, t)) = &mut self.previous {
            *t += dt;
            if state.blend_transition <= 0.0 || self.state_time >= state.blend_transition {
                self.previous = None;
            }
        }
        let mut ctx = self.context(placeholders, molang);
        // `query.all_animations_finished` / `any_animation_finished`.
        let finished: Vec<bool> = state_animations(project, &state)
            .map(|(a, _)| a.loop_mode == "once" && playback_time(a, self.state_time).1)
            .collect();
        let all = !finished.is_empty() && finished.iter().all(|f| *f);
        let any = finished.iter().any(|f| *f);
        ctx.queries
            .insert("query.all_animations_finished".into(), f64::from(all));
        ctx.queries
            .insert("query.any_animation_finished".into(), f64::from(any));
        let target = state.transitions.iter().find_map(|t| {
            let cond = t.condition.trim();
            if cond.is_empty() {
                return None;
            }
            (molang.eval(cond, &mut ctx) != 0.0)
                .then(|| controller.state(&t.target))
                .flatten()
        })?;
        let target = target.clone();
        // on_exit of the old state, on_entry of the new one.
        for script in [&state.on_exit, &target.on_entry] {
            if !script.trim().is_empty() {
                molang.eval(script, &mut ctx);
            }
        }
        self.variables = ctx.variables.clone();
        self.previous = Some((self.state.clone(), self.state_time));
        self.state = target.uuid.to_string();
        self.state_time = 0.0;
        Some(target.name)
    }

    /// Pose of the current state, cross-faded with the previous state
    /// during the new state's `blend_transition`.
    pub fn pose(
        &self,
        project: &Project,
        controller: &AnimationController,
        placeholders: &str,
        sampler: &mut Sampler,
        molang: &mut Molang,
    ) -> Pose {
        let mut out = Pose::new();
        let Some(state) = controller.state(&self.state) else {
            return out;
        };
        let fade = match &self.previous {
            Some(_) if state.blend_transition > 0.0 => {
                (self.state_time / state.blend_transition).clamp(0.0, 1.0)
            }
            _ => 1.0,
        };
        let mut layers: Vec<(&State, f64, f64)> = vec![(state, self.state_time, fade)];
        if fade < 1.0
            && let Some((prev, t)) = &self.previous
            && let Some(p) = controller.state(prev)
        {
            layers.push((p, *t, 1.0 - fade));
        }
        let mut ctx = self.context(placeholders, molang);
        for (st, time, weight) in layers {
            for (anim, blend) in state_animations(project, st) {
                let w = if blend.trim().is_empty() {
                    1.0
                } else {
                    molang.eval(blend, &mut ctx)
                } * weight;
                if w == 0.0 {
                    continue;
                }
                let (t, _) = playback_time(anim, time);
                for (bone, p) in sampler.pose(project, anim, t) {
                    add_weighted(out.entry(bone).or_default(), &p, w);
                }
            }
        }
        out
    }
}

fn add_weighted(acc: &mut BonePose, p: &BonePose, w: f64) {
    for i in 0..3 {
        acc.rotation[i] += p.rotation[i] * w;
        acc.position[i] += p.position[i] * w;
        acc.scale[i] *= 1.0 + (p.scale[i] - 1.0) * w;
    }
}

/// Convenience for callers that keep the selected controller by UUID.
pub fn find(controllers: &[AnimationController], uuid: Uuid) -> Option<&AnimationController> {
    controllers.iter().find(|c| c.uuid == uuid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::Group;
    use bb_core::animation::{Animation, Keyframe};
    use bb_core::controller::{StateAnimation, Transition};

    #[test]
    fn transitions_and_blending() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                name: "body".into(),
                ..Default::default()
            },
            None,
        );
        let mut walk = Animation {
            name: "animation.x.walk".into(),
            loop_mode: "loop".into(),
            ..Default::default()
        };
        walk.animator_mut(g, "body").keyframes.push(Keyframe::new(
            "rotation",
            0.0,
            [40.0, 0.0, 0.0],
        ));
        let walk_id = walk.uuid.to_string();
        p.animations.push(walk);

        let mut c = AnimationController::new("controller.animation.x");
        let mut moving = State::new("moving");
        moving.animations.push(StateAnimation {
            uuid: bb_core::new_uuid(),
            key: "walk".into(),
            animation: walk_id,
            blend_value: String::new(),
        });
        moving.blend_transition = 1.0;
        moving.on_entry = "v.entered = 7;".into();
        c.states[0].transitions.push(Transition {
            uuid: bb_core::new_uuid(),
            target: moving.uuid.to_string(),
            condition: "q.is_moving".into(),
        });
        c.states.push(moving);

        let mut molang = Molang::default();
        let mut sampler = Sampler::default();
        let mut prev = ControllerPreview::new(&c);
        assert_eq!(prev.step(&p, &c, "q.is_moving = 0", 0.1, &mut molang), None);
        assert_eq!(
            prev.step(&p, &c, "q.is_moving = 1", 0.1, &mut molang),
            Some("moving".into())
        );
        assert_eq!(prev.variables.get("variable.entered"), Some(&7.0));
        prev.step(&p, &c, "q.is_moving = 1", 0.5, &mut molang);
        let pose = prev.pose(&p, &c, "", &mut sampler, &mut molang);
        // Halfway through the 1 s blend: half of the walk rotation.
        assert!((pose[&g].rotation[0] - 20.0).abs() < 1e-6, "{:?}", pose[&g]);
    }
}
