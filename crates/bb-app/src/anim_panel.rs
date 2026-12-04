//! Animate mode: animation list, playback and the timeline with keyframes
//! (Blockbench's `timeline.js`), plus the keyframe properties panel.

use bb_anim::Sampler;
use bb_core::animation::{Animation, Interpolation, Keyframe};
use bb_core::{Pose, Uuid};
use bb_history::Aspects;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};

use crate::app::BlockrustApp;

pub const CHANNELS: [&str; 3] = ["rotation", "position", "scale"];
pub const EFFECT_CHANNELS: [&str; 3] = ["sound", "particle", "timeline"];

/// A null object (IK helper) element.
pub fn is_null_object(app: &BlockrustApp, uuid: Uuid) -> bool {
    matches!(app.project.element(uuid), Some(bb_core::Element::Other(o)) if o.kind == "null_object")
}

/// Keyframe channels a node can be animated on.
pub fn node_channels(app: &BlockrustApp, uuid: Uuid) -> &'static [&'static str] {
    if is_null_object(app, uuid) {
        &CHANNELS[1..2]
    } else {
        &CHANNELS
    }
}

/// One lane of the timeline.
#[derive(Clone)]
struct Row {
    /// Animator key: a node UUID or `effects`.
    key: String,
    node: Option<Uuid>,
    channel: &'static str,
    label: String,
    first: bool,
}

fn channel_color(channel: &str) -> Color32 {
    // Blockbench's channel colors.
    match channel {
        "rotation" => Color32::from_rgb(0xff, 0x55, 0x55),
        "position" => Color32::from_rgb(0x5a, 0xd1, 0x4a),
        "scale" => Color32::from_rgb(0x4b, 0x9b, 0xff),
        "sound" => Color32::from_rgb(0xff, 0xc8, 0x3c),
        "particle" => Color32::from_rgb(0xc8, 0x7d, 0xff),
        "timeline" => Color32::from_rgb(0x3c, 0xdc, 0xd2),
        _ => Color32::GRAY,
    }
}

#[derive(Default)]
pub struct AnimState {
    pub current: Option<Uuid>,
    pub time: f64,
    pub playing: bool,
    last_frame: Option<std::time::Instant>,
    pub selected_keyframes: Vec<Uuid>,
    pub sampler: Sampler,
    pub zoom: f32,
    drag: Option<KeyframeDrag>,
    scrubbing: bool,
    /// Pose shown this frame (computed once per frame by the viewport).
    pub pose: Option<Pose>,
    /// The bottom panel shows animation controllers instead of the timeline.
    pub show_controllers: bool,
    /// Graph editor instead of keyframe lanes.
    pub graph: bool,
    /// Axis shown in the graph editor (0..3).
    pub graph_axis: usize,
    graph_drag: Option<GraphDrag>,
    pub controllers: crate::controller_panel::ControllerUi,
}

struct GraphDrag {
    start: Pos2,
    originals: Vec<(Uuid, f64, f64)>,
    axis: usize,
    /// Dragging a bezier handle (keyframe, left side) instead of keyframes.
    handle: Option<(Uuid, bool)>,
}

struct KeyframeDrag {
    start_x: f32,
    /// Original times of the dragged keyframes.
    originals: Vec<(Uuid, f64)>,
}

impl AnimState {
    pub fn reset(&mut self) {
        *self = AnimState::default();
    }
}

pub fn current_animation(app: &BlockrustApp) -> Option<&Animation> {
    let id = app.anim.current?;
    app.project.animations.iter().find(|a| a.uuid == id)
}

fn current_index(app: &BlockrustApp) -> Option<usize> {
    let id = app.anim.current?;
    app.project.animations.iter().position(|a| a.uuid == id)
}

/// Pose of the current animation at the current time (for the viewport),
/// or of the animation controller being previewed.
pub fn current_pose(app: &mut BlockrustApp) -> Option<Pose> {
    if app.anim.show_controllers
        && let Some(pose) = crate::controller_panel::preview_pose(app)
    {
        return Some(pose);
    }
    let index = current_index(app)?;
    let time = app.anim.time;
    let anim = app.project.animations[index].clone();
    Some(app.anim.sampler.pose(&app.project, &anim, time))
}

/// The bone the animate tools act on: the selected group, or the parent
/// group of the selected element.
pub fn selected_bone(app: &BlockrustApp) -> Option<Uuid> {
    let first = *app.selection.first()?;
    if app.project.group(first).is_some() || is_null_object(app, first) {
        Some(first)
    } else {
        app.project.parent_of(first)
    }
}

fn edit_animations(app: &mut BlockrustApp, label: &str, f: impl FnOnce(&mut BlockrustApp)) {
    app.history
        .begin(&app.project, Aspects::default().with_animations());
    f(app);
    app.history.finish(&app.project, label, &Aspects::default());
    app.changed();
}

pub fn new_animation(app: &mut BlockrustApp) {
    let base = app
        .project
        .extra
        .get("model_identifier")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            if app.project.name.is_empty() {
                "model".into()
            } else {
                app.project.name.clone()
            }
        });
    let n = app.project.animations.len() + 1;
    let anim = Animation {
        name: format!(
            "animation.{base}.new{}",
            if n > 1 { n.to_string() } else { String::new() }
        ),
        ..Default::default()
    };
    let id = anim.uuid;
    edit_animations(app, "Add Animation", |app| {
        app.project.animations.push(anim)
    });
    app.anim.current = Some(id);
    app.anim.time = 0.0;
}

/// Adds (or overwrites) a keyframe for `bone` on `channel` at the current
/// time, holding the currently displayed value.
pub fn add_keyframe(app: &mut BlockrustApp, bone: Uuid, channel: &str) {
    let Some(index) = current_index(app) else {
        return app.set_status("Create an animation first");
    };
    let Some(name) = app.project.node_name(bone).map(str::to_owned) else {
        return;
    };
    let null = is_null_object(app, bone);
    let anim = app.project.animations[index].clone();
    let time = anim.snap_time(app.anim.time);
    let value = app
        .anim
        .sampler
        .bone(&anim, bone, time)
        .map(|p| match channel {
            "rotation" => p.rotation,
            "position" => p.position,
            _ => p.scale,
        })
        .unwrap_or(if channel == "scale" {
            [1.0; 3]
        } else {
            [0.0; 3]
        });
    let mut new_id = None;
    edit_animations(app, "Add Keyframe", |app| {
        let a = &mut app.project.animations[index];
        let animator = a.animator_mut(bone, &name);
        if null {
            animator.kind = "null_object".into();
        }
        animator
            .keyframes
            .retain(|k| !(k.channel == channel && (k.time - time).abs() < 1e-6));
        let kf = Keyframe::new(channel, time, value);
        new_id = Some(kf.uuid);
        animator.keyframes.push(kf);
    });
    app.anim.selected_keyframes = new_id.into_iter().collect();
}

/// Adds a sound, particle or timeline keyframe at the current time.
pub fn add_effect_keyframe(app: &mut BlockrustApp, channel: &str) {
    let Some(index) = current_index(app) else {
        return app.set_status("Create an animation first");
    };
    let time = app.project.animations[index].snap_time(app.anim.time);
    let point = match channel {
        "timeline" => bb_core::DataPoint::effect(&[("script", "")]),
        _ => bb_core::DataPoint::effect(&[("effect", "")]),
    };
    let kf = Keyframe::effect(channel, time, point);
    let id = kf.uuid;
    edit_animations(app, "Add Keyframe", |app| {
        app.project.animations[index]
            .effects_mut()
            .keyframes
            .push(kf)
    });
    app.anim.selected_keyframes = vec![id];
}

pub fn delete_selected_keyframes(app: &mut BlockrustApp) {
    let Some(index) = current_index(app) else {
        return;
    };
    let selected = std::mem::take(&mut app.anim.selected_keyframes);
    if selected.is_empty() {
        return;
    }
    edit_animations(app, "Delete Keyframes", |app| {
        for (_, an) in &mut app.project.animations[index].animators {
            an.keyframes.retain(|k| !selected.contains(&k.uuid));
        }
    });
}

pub fn toggle_play(app: &mut BlockrustApp) {
    let Some(anim) = current_animation(app) else {
        return;
    };
    let length = if anim.length > 0.0 {
        anim.length
    } else {
        anim.max_keyframe_time()
    };
    let looping = anim.loop_mode == "loop";
    app.anim.playing = !app.anim.playing;
    if app.anim.playing && !looping && app.anim.time >= length {
        app.anim.time = 0.0;
    }
    app.anim.last_frame = None;
}

/// Advances playback; call once per frame in Animate mode.
pub fn tick(app: &mut BlockrustApp, ctx: &egui::Context) {
    if !app.anim.playing {
        app.anim.last_frame = None;
        return;
    }
    let now = std::time::Instant::now();
    let dt = app
        .anim
        .last_frame
        .map_or(0.0, |t| (now - t).as_secs_f64())
        .min(0.1);
    app.anim.last_frame = Some(now);
    let Some(anim) = current_animation(app) else {
        app.anim.playing = false;
        return;
    };
    let (t, stop) = bb_anim::playback_time(anim, app.anim.time + dt);
    app.anim.time = t;
    if stop {
        app.anim.playing = false;
    }
    app.changed();
    ctx.request_repaint();
}

/// Lanes shown in the timeline: effects (when used or the animation has
/// none yet hidden), then animated bones and null objects in outliner
/// order, plus the selected one.
fn timeline_rows(app: &BlockrustApp, anim: &Animation, show_effects: bool) -> Vec<Row> {
    let selected = selected_bone(app);
    let mut rows = Vec::new();
    if show_effects || anim.effects().is_some_and(|e| !e.keyframes.is_empty()) {
        for (i, channel) in EFFECT_CHANNELS.iter().enumerate() {
            rows.push(Row {
                key: "effects".into(),
                node: None,
                channel,
                label: if i == 0 {
                    format!("Effects  {channel}")
                } else {
                    (*channel).into()
                },
                first: i == 0,
            });
        }
    }
    let mut nodes = Vec::new();
    bb_core::outliner::visit(&app.project.outliner, &mut |n, _| {
        let u = n.uuid();
        let animatable = app.project.group(u).is_some() || is_null_object(app, u);
        if animatable
            && (anim.animator(u).is_some_and(|a| !a.keyframes.is_empty()) || Some(u) == selected)
        {
            nodes.push(u);
        }
    });
    for u in nodes {
        let name = app.project.node_name(u).unwrap_or_default().to_owned();
        for (i, channel) in node_channels(app, u).iter().enumerate() {
            rows.push(Row {
                key: u.to_string(),
                node: Some(u),
                channel,
                label: if i == 0 {
                    format!("{name}  {channel}")
                } else {
                    (*channel).into()
                },
                first: i == 0,
            });
        }
    }
    rows
}

pub fn timeline(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.anim.show_controllers, false, "Timeline");
        ui.selectable_value(&mut app.anim.show_controllers, true, "Controllers");
        if !app.anim.show_controllers {
            ui.separator();
            ui.toggle_value(&mut app.anim.graph, "Graph")
                .on_hover_text("Graph editor: keyframe values as curves");
            if app.anim.graph {
                for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                    ui.selectable_value(&mut app.anim.graph_axis, i, axis);
                }
            }
            ui.toggle_value(&mut app.anim.controllers.show_effects, "Effects")
                .on_hover_text("Show the sound, particle and timeline script lanes");
        }
    });
    ui.separator();
    if app.anim.show_controllers {
        crate::controller_panel::show(app, ui);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(230.0);
            controls(app, ui);
        });
        ui.separator();
        ui.vertical(|ui| {
            if app.anim.graph {
                graph_view(app, ui);
            } else {
                keyframe_lanes(app, ui);
            }
        });
    });
}

fn controls(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.strong("Animation");
        if ui.small_button("+ New").clicked() {
            new_animation(app);
        }
        if current_index(app).is_some() && ui.small_button("Delete").clicked() {
            let id = app.anim.current.take();
            edit_animations(app, "Delete Animation", |app| {
                app.project.animations.retain(|a| Some(a.uuid) != id)
            });
            app.anim.current = app.project.animations.first().map(|a| a.uuid);
        }
    });
    if app.anim.current.is_none() || current_index(app).is_none() {
        app.anim.current = app.project.animations.first().map(|a| a.uuid);
    }
    let names: Vec<(Uuid, String)> = app
        .project
        .animations
        .iter()
        .map(|a| (a.uuid, a.name.clone()))
        .collect();
    if names.is_empty() {
        ui.weak("No animations yet. Click + New.");
        return;
    }
    let current_name = current_animation(app)
        .map(|a| a.name.clone())
        .unwrap_or_default();
    egui::ComboBox::from_id_salt("animation_select")
        .width(220.0)
        .selected_text(current_name)
        .show_ui(ui, |ui| {
            for (id, name) in &names {
                if ui
                    .selectable_label(app.anim.current == Some(*id), name)
                    .clicked()
                {
                    app.anim.current = Some(*id);
                    app.anim.time = 0.0;
                    app.anim.selected_keyframes.clear();
                    app.changed();
                }
            }
        });
    let Some(index) = current_index(app) else {
        return;
    };
    let before = app.project.animations[index].clone();
    let mut a = before.clone();
    egui::Grid::new("anim_props").num_columns(2).show(ui, |ui| {
        ui.label("Name");
        ui.text_edit_singleline(&mut a.name);
        ui.end_row();
        ui.label("Length");
        ui.add(
            egui::DragValue::new(&mut a.length)
                .range(0.0..=600.0)
                .speed(0.05)
                .suffix(" s"),
        );
        ui.end_row();
        ui.label("Loop");
        egui::ComboBox::from_id_salt("loop_mode")
            .selected_text(&a.loop_mode)
            .show_ui(ui, |ui| {
                for m in ["once", "hold", "loop"] {
                    ui.selectable_value(&mut a.loop_mode, m.to_string(), m);
                }
            });
        ui.end_row();
        ui.label("Snapping");
        ui.add(
            egui::DragValue::new(&mut a.snapping)
                .range(1.0..=500.0)
                .suffix(" fps"),
        );
        ui.end_row();
    });
    if a != before {
        app.begin_edit("Animation Properties", Aspects::default().with_animations());
        app.project.animations[index] = a;
        app.changed();
    }
    ui.horizontal(|ui| {
        let label = if app.anim.playing { "Pause" } else { "Play" };
        if ui.button(label).on_hover_text("Space").clicked() {
            toggle_play(app);
        }
        if ui.button("|<").on_hover_text("Go to start").clicked() {
            app.anim.time = 0.0;
            app.changed();
        }
        ui.monospace(format!("{:.2} s", app.anim.time));
    });
}

fn keyframe_lanes(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let Some(index) = current_index(app) else {
        ui.weak("Select or create an animation.");
        return;
    };
    let anim = app.project.animations[index].clone();
    let rows = timeline_rows(app, &anim, app.anim.controllers.show_effects);
    let label_w = 140.0;
    let lane_h = 18.0;
    let ruler_h = 22.0;
    let height = (ruler_h + rows.len() as f32 * lane_h + 8.0).max(ui.available_height());
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(0x1a, 0x1d, 0x22));

    if app.anim.zoom <= 0.0 {
        app.anim.zoom = 1.0;
    }
    let length = anim.length.max(anim.max_keyframe_time()).max(0.5);
    let area = Rect::from_min_max(Pos2::new(rect.left() + label_w, rect.top()), rect.max);
    let px_per_s = (area.width() - 16.0) / length as f32 * app.anim.zoom;
    let x_of = |t: f64| area.left() + 8.0 + t as f32 * px_per_s;
    let t_of = |x: f32| ((x - area.left() - 8.0) / px_per_s).max(0.0) as f64;

    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 && ui.input(|i| i.modifiers.command) {
            app.anim.zoom = (app.anim.zoom * 1.1f32.powf(scroll / 50.0)).clamp(0.25, 20.0);
        }
    }

    // Ruler with second and frame ticks.
    let ruler = Rect::from_min_max(area.min, Pos2::new(area.right(), area.top() + ruler_h));
    painter.rect_filled(ruler, 0.0, Color32::from_rgb(0x24, 0x28, 0x2f));
    let frame = 1.0 / anim.snapping.max(1.0);
    let show_frames = frame as f32 * px_per_s > 6.0;
    let mut t = 0.0;
    while t <= length + 1e-9 {
        let x = x_of(t);
        let whole = (t - t.round()).abs() < 1e-6;
        if whole || show_frames {
            let h = if whole { ruler_h } else { 6.0 };
            painter.line_segment(
                [
                    Pos2::new(x, ruler.bottom() - h),
                    Pos2::new(x, rect.bottom()),
                ],
                Stroke::new(
                    1.0,
                    if whole {
                        Color32::from_gray(70)
                    } else {
                        Color32::from_gray(40)
                    },
                ),
            );
            if whole {
                painter.text(
                    Pos2::new(x + 3.0, ruler.top() + 3.0),
                    egui::Align2::LEFT_TOP,
                    format!("{t:.0}"),
                    egui::FontId::proportional(11.0),
                    Color32::from_gray(160),
                );
            }
        }
        t += if show_frames { frame } else { 1.0 };
    }
    // End of the animation.
    if anim.length > 0.0 {
        let x = x_of(anim.length);
        painter.line_segment(
            [Pos2::new(x, ruler.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.5, Color32::from_gray(110)),
        );
    }

    // Lanes and keyframes.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let press = if response.drag_started() {
        ui.input(|i| i.pointer.press_origin())
    } else {
        pointer
    };
    let mut hovered_kf: Option<Uuid> = None;
    let mut hovered_lane: Option<Row> = None;
    let mut y = ruler.bottom();
    for row in &rows {
        let channel = row.channel;
        let lane = Rect::from_min_max(
            Pos2::new(rect.left(), y),
            Pos2::new(rect.right(), y + lane_h),
        );
        if row.first {
            painter.line_segment(
                [lane.left_top(), lane.right_top()],
                Stroke::new(1.0, Color32::from_gray(55)),
            );
        }
        painter.text(
            Pos2::new(
                rect.left() + 8.0 + if row.first { 0.0 } else { 12.0 },
                lane.center().y,
            ),
            egui::Align2::LEFT_CENTER,
            &row.label,
            egui::FontId::proportional(11.5),
            if row.first {
                Color32::from_gray(220)
            } else {
                channel_color(channel).gamma_multiply(0.9)
            },
        );
        if press.is_some_and(|p| lane.contains(p) && p.x > area.left()) {
            hovered_lane = Some(row.clone());
        }
        if let Some((_, animator)) = anim.animators.iter().find(|(k, _)| *k == row.key) {
            for kf in animator.channel(channel) {
                let c = Pos2::new(x_of(kf.time), lane.center().y);
                let selected = app.anim.selected_keyframes.contains(&kf.uuid);
                let r = 5.0;
                let pts = vec![
                    c + Vec2::new(0.0, -r),
                    c + Vec2::new(r, 0.0),
                    c + Vec2::new(0.0, r),
                    c + Vec2::new(-r, 0.0),
                ];
                let fill = if kf.interpolation == Interpolation::Step {
                    Color32::from_gray(30)
                } else {
                    channel_color(channel)
                };
                let stroke = if selected {
                    Stroke::new(2.0, Color32::WHITE)
                } else {
                    Stroke::new(1.0, channel_color(channel))
                };
                if row.node.is_none() {
                    // Effects are drawn as squares, like Blockbench.
                    painter.rect(
                        Rect::from_center_size(c, Vec2::splat(r * 1.6)),
                        1.0,
                        fill,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                } else {
                    painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
                }
                if press.is_some_and(|p| p.distance(c) < 7.0) {
                    hovered_kf = Some(kf.uuid);
                }
            }
        }
        y += lane_h;
    }
    if rows.is_empty() {
        painter.text(
            area.center(),
            egui::Align2::CENTER_CENTER,
            "Select a bone (group) in the outliner to animate it",
            egui::FontId::proportional(12.0),
            Color32::from_gray(140),
        );
    }

    // Playhead.
    let px = x_of(app.anim.time);
    painter.line_segment(
        [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
        Stroke::new(1.5, Color32::from_rgb(0x3e, 0x90, 0xff)),
    );

    // --- interaction ---
    let shift = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    if response.clicked() || response.drag_started() {
        let p = press.unwrap_or_default();
        if let Some(id) = hovered_kf {
            if shift {
                if let Some(i) = app.anim.selected_keyframes.iter().position(|k| *k == id) {
                    app.anim.selected_keyframes.remove(i);
                } else {
                    app.anim.selected_keyframes.push(id);
                }
            } else if !app.anim.selected_keyframes.contains(&id) {
                app.anim.selected_keyframes = vec![id];
            }
            if response.drag_started() {
                let originals = anim
                    .animators
                    .iter()
                    .flat_map(|(_, a)| a.keyframes.iter())
                    .filter(|k| app.anim.selected_keyframes.contains(&k.uuid))
                    .map(|k| (k.uuid, k.time))
                    .collect();
                app.history
                    .begin(&app.project, Aspects::default().with_animations());
                app.edit_label = "Move Keyframes".into();
                app.anim.drag = Some(KeyframeDrag {
                    start_x: p.x,
                    originals,
                });
            }
        } else if p.x > area.left() {
            // Click or drag on empty space scrubs the time.
            if !shift {
                app.anim.selected_keyframes.clear();
            }
            app.anim.scrubbing = true;
        }
    }
    if response.double_clicked()
        && hovered_kf.is_none()
        && let Some(row) = hovered_lane
    {
        app.anim.time = anim.snap_time(t_of(press.unwrap_or_default().x));
        match row.node {
            Some(node) => add_keyframe(app, node, row.channel),
            None => add_effect_keyframe(app, row.channel),
        }
    }
    if app.anim.scrubbing {
        if let Some(p) = pointer.or(press) {
            let t = anim.snap_time(t_of(p.x));
            if t != app.anim.time {
                app.anim.time = t;
                app.anim.playing = false;
                app.changed();
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            app.anim.scrubbing = false;
        }
    }
    if let Some(drag) = &app.anim.drag {
        if let Some(p) = pointer {
            let dt = ((p.x - drag.start_x) / px_per_s) as f64;
            let originals = drag.originals.clone();
            let a = &mut app.project.animations[index];
            let snapped: Vec<(Uuid, f64)> = originals
                .iter()
                .map(|(u, t)| (*u, a.snap_time(t + dt)))
                .collect();
            for (_, an) in &mut a.animators {
                for k in &mut an.keyframes {
                    if let Some((_, t)) = snapped.iter().find(|(u, _)| *u == k.uuid) {
                        k.time = *t;
                    }
                }
            }
            app.changed();
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            app.anim.drag = None;
            let label = std::mem::take(&mut app.edit_label);
            app.history.finish(&app.project, label, &Aspects::default());
        }
    }
}

/// Right panel in Animate mode: bone keyframe buttons and the selected keyframe.
pub fn properties(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.heading("Keyframe");
    ui.separator();
    if let Some(bone) = selected_bone(app) {
        let name = app.project.node_name(bone).unwrap_or_default().to_owned();
        let null = is_null_object(app, bone);
        ui.label(format!(
            "{}: {name}",
            if null { "Null object" } else { "Bone" }
        ));
        ui.horizontal(|ui| {
            for &channel in node_channels(app, bone) {
                let label = format!("+ {}", channel[..1].to_uppercase());
                if ui
                    .add(egui::Button::new(
                        egui::RichText::new(label).color(channel_color(channel)),
                    ))
                    .on_hover_text(format!("Add a {channel} keyframe at the current time"))
                    .clicked()
                {
                    add_keyframe(app, bone, channel);
                }
            }
        });
        if null {
            crate::properties_panel::null_object_settings(app, ui, bone);
        }
    } else {
        ui.weak("Select a bone (group) to add keyframes.");
    }
    ui.horizontal(|ui| {
        ui.label("Effects:");
        for channel in EFFECT_CHANNELS {
            if ui
                .add(egui::Button::new(
                    egui::RichText::new(format!("+ {channel}")).color(channel_color(channel)),
                ))
                .on_hover_text(format!("Add a {channel} keyframe at the current time"))
                .clicked()
            {
                app.anim.controllers.show_effects = true;
                add_effect_keyframe(app, channel);
            }
        }
    });
    ui.add_space(8.0);

    let Some(index) = current_index(app) else {
        return;
    };
    let [selected] = app.anim.selected_keyframes.as_slice() else {
        if app.anim.selected_keyframes.len() > 1 {
            ui.label(format!(
                "{} keyframes selected",
                app.anim.selected_keyframes.len()
            ));
        } else {
            ui.weak("Click a keyframe in the timeline to edit it. Double-click a lane to add one.");
        }
        return;
    };
    let selected = *selected;
    let found = app.project.animations[index]
        .animators
        .iter()
        .enumerate()
        .find_map(|(ai, (_, a))| {
            a.keyframes
                .iter()
                .position(|k| k.uuid == selected)
                .map(|ki| (ai, ki))
        });
    let Some((ai, ki)) = found else { return };
    let before = app.project.animations[index].animators[ai].1.keyframes[ki].clone();
    let mut kf = before.clone();
    ui.label(egui::RichText::new(&kf.channel).color(channel_color(&kf.channel)));
    egui::Grid::new("kf_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Time");
            ui.add(
                egui::DragValue::new(&mut kf.time)
                    .range(0.0..=600.0)
                    .speed(0.01)
                    .suffix(" s"),
            );
            ui.end_row();
            if !kf.is_transform() {
                let fields: &[(&str, &str)] = match kf.channel.as_str() {
                    "sound" => &[("effect", "Sound"), ("file", "File")],
                    "particle" => &[
                        ("effect", "Particle"),
                        ("locator", "Locator"),
                        ("script", "Script"),
                        ("file", "File"),
                    ],
                    _ => &[("script", "Script")],
                };
                if let Some(point) = kf.data_points.first_mut() {
                    for (key, label) in fields {
                        ui.label(*label);
                        let mut v = point.field(key).to_owned();
                        let edit = if *key == "script" {
                            egui::TextEdit::multiline(&mut v)
                                .desired_rows(3)
                                .code_editor()
                        } else {
                            egui::TextEdit::singleline(&mut v)
                        };
                        if ui.add(edit.desired_width(160.0)).changed() {
                            point.set_field(key, &v);
                        }
                        ui.end_row();
                    }
                }
                return;
            }
            for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
                ui.label(axis);
                if let Some(point) = kf.data_points.first_mut() {
                    ui.add(
                        egui::TextEdit::singleline(&mut point.values[i])
                            .desired_width(160.0)
                            .hint_text("0 or Molang"),
                    );
                }
                ui.end_row();
            }
            ui.label("Interpolation");
            egui::ComboBox::from_id_salt("interp")
                .selected_text(kf.interpolation.name())
                .show_ui(ui, |ui| {
                    for i in Interpolation::ALL {
                        ui.selectable_value(&mut kf.interpolation, i, i.name());
                    }
                });
            ui.end_row();
        });
    ui.weak("Values accept Molang, e.g. math.sin(q.anim_time * 360) * 20");
    if ui.button("Delete Keyframe").on_hover_text("Del").clicked() {
        delete_selected_keyframes(app);
        return;
    }
    if kf != before {
        if let Some(a) = app.project.animations.get(index) {
            kf.time = a.snap_time(kf.time);
        }
        app.begin_edit("Edit Keyframe", Aspects::default().with_animations());
        app.project.animations[index].animators[ai].1.keyframes[ki] = kf;
        app.changed();
    }
}

/// Animate-mode gizmo: writes the dragged rotation/position into a keyframe
/// at the current time. Returns the keyframe channel and its value at the
/// start of the drag.
pub fn begin_gizmo_keyframe(app: &mut BlockrustApp, bone: Uuid, channel: &str) -> Option<[f64; 3]> {
    let index = current_index(app)?;
    if !node_channels(app, bone).contains(&channel) {
        return None;
    }
    let anim = app.project.animations[index].clone();
    let time = anim.snap_time(app.anim.time);
    let start = app
        .anim
        .sampler
        .bone(&anim, bone, time)
        .map(|p| {
            if channel == "rotation" {
                p.rotation
            } else {
                p.position
            }
        })
        .unwrap_or([0.0; 3]);
    app.begin_edit("Animate", Aspects::default().with_animations());
    Some(start)
}

pub fn set_gizmo_keyframe(app: &mut BlockrustApp, bone: Uuid, channel: &str, value: [f64; 3]) {
    let Some(index) = current_index(app) else {
        return;
    };
    let Some(name) = app.project.node_name(bone).map(str::to_owned) else {
        return;
    };
    let null = is_null_object(app, bone);
    let a = &mut app.project.animations[index];
    let time = a.snap_time(app.anim.time);
    let animator = a.animator_mut(bone, &name);
    if null {
        animator.kind = "null_object".into();
    }
    match animator
        .keyframes
        .iter_mut()
        .find(|k| k.channel == channel && (k.time - time).abs() < 1e-6)
    {
        Some(k) => {
            if let Some(p) = k.data_points.first_mut() {
                p.values = value.map(bb_core::animation::format_number);
            }
        }
        None => animator.keyframes.push(Keyframe::new(channel, time, value)),
    }
    app.changed();
}

/// Handle of a bezier keyframe in the graph editor.
#[derive(Clone, Copy, PartialEq)]
enum GraphHit {
    Keyframe(Uuid),
    Handle(Uuid, bool),
}

/// Graph editor (Blockbench's `graph_editor`): the selected node's channels
/// as value curves over time on one axis. Drag keyframes to change time and
/// value, and bezier handles to shape the curve.
fn graph_view(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let Some(index) = current_index(app) else {
        ui.weak("Select or create an animation.");
        return;
    };
    let anim = app.project.animations[index].clone();
    let selected_node = app
        .anim
        .selected_keyframes
        .first()
        .and_then(|id| {
            anim.animators
                .iter()
                .find(|(_, a)| a.keyframes.iter().any(|k| k.uuid == *id))
                .and_then(|(k, _)| k.parse::<Uuid>().ok())
        })
        .or_else(|| selected_bone(app));
    let Some(node) = selected_node else {
        ui.weak("Select a bone or a keyframe to see its curves.");
        return;
    };
    let axis = app.anim.graph_axis.min(2);
    let channels = node_channels(app, node);
    let keyframes: Vec<Keyframe> = anim
        .animator(node)
        .map(|a| {
            a.keyframes
                .iter()
                .filter(|k| k.is_transform())
                .cloned()
                .collect()
        })
        .unwrap_or_default();

    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), ui.available_height().max(140.0)),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(0x1a, 0x1d, 0x22));
    let length = anim.length.max(anim.max_keyframe_time()).max(0.5);
    if app.anim.zoom <= 0.0 {
        app.anim.zoom = 1.0;
    }
    let area = rect.shrink2(Vec2::new(10.0, 14.0));
    let px_per_s = area.width() / length as f32 * app.anim.zoom;
    let x_of = |t: f64| area.left() + t as f32 * px_per_s;
    let t_of = |x: f32| ((x - area.left()) / px_per_s).max(0.0) as f64;

    // Sample the curves to find the value range.
    let steps = (area.width() / 3.0).max(10.0) as usize;
    let mut curves: Vec<(&str, Vec<(f64, f64)>)> = Vec::new();
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for &channel in channels {
        let refs: Vec<&Keyframe> = keyframes.iter().filter(|k| k.channel == channel).collect();
        if refs.is_empty() {
            continue;
        }
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = length * i as f64 / steps as f64 / f64::from(app.anim.zoom);
            if let Some(v) = app.anim.sampler.channel(&refs, t) {
                lo = lo.min(v[axis]);
                hi = hi.max(v[axis]);
                pts.push((t, v[axis]));
            }
        }
        for k in &refs {
            let v = app.anim.sampler.calc(k, axis, 0, k.time);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        curves.push((channel, pts));
    }
    if curves.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No keyframes on this node yet",
            egui::FontId::proportional(12.0),
            Color32::from_gray(140),
        );
        return;
    }
    if hi - lo < 1.0 {
        let mid = (hi + lo) / 2.0;
        lo = mid - 1.0;
        hi = mid + 1.0;
    }
    let pad = (hi - lo) * 0.12;
    let (lo, hi) = (lo - pad, hi + pad);
    let y_of = |v: f64| area.bottom() - ((v - lo) / (hi - lo)) as f32 * area.height();
    let v_per_px = (hi - lo) / f64::from(area.height());

    // Grid: zero line and value labels.
    for i in 0..=4 {
        let v = lo + (hi - lo) * f64::from(i) / 4.0;
        let y = y_of(v);
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, Color32::from_gray(38)),
        );
        painter.text(
            Pos2::new(rect.left() + 2.0, y - 1.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{v:.1}"),
            egui::FontId::proportional(10.0),
            Color32::from_gray(110),
        );
    }
    if lo < 0.0 && hi > 0.0 {
        let y = y_of(0.0);
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, Color32::from_gray(70)),
        );
    }
    for (channel, pts) in &curves {
        let line: Vec<Pos2> = pts
            .iter()
            .map(|(t, v)| Pos2::new(x_of(*t), y_of(*v)))
            .collect();
        painter.add(egui::Shape::line(
            line,
            Stroke::new(1.6, channel_color(channel)),
        ));
    }

    // Keyframes and bezier handles.
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let press = if response.drag_started() {
        ui.input(|i| i.pointer.press_origin())
    } else {
        pointer
    };
    let mut hit: Option<GraphHit> = None;
    for k in &keyframes {
        if !channels.contains(&k.channel.as_str()) {
            continue;
        }
        let v = app.anim.sampler.calc(k, axis, 0, k.time);
        let c = Pos2::new(x_of(k.time), y_of(v));
        let selected = app.anim.selected_keyframes.contains(&k.uuid);
        if selected && k.interpolation == Interpolation::Bezier {
            for left in [true, false] {
                let side = if left { "left" } else { "right" };
                let ht = k.bezier_handle(&format!("bezier_{side}_time"))[axis];
                let hv = k.bezier_handle(&format!("bezier_{side}_value"))[axis];
                let h = Pos2::new(x_of(k.time + ht), y_of(v + hv));
                painter.line_segment([c, h], Stroke::new(1.0, Color32::from_gray(160)));
                painter.circle_filled(h, 3.5, Color32::from_gray(220));
                if press.is_some_and(|p| p.distance(h) < 6.0) {
                    hit = Some(GraphHit::Handle(k.uuid, left));
                }
            }
        }
        painter.circle(
            c,
            if selected { 5.0 } else { 4.0 },
            channel_color(&k.channel),
            Stroke::new(if selected { 2.0 } else { 1.0 }, Color32::WHITE),
        );
        if hit.is_none() && press.is_some_and(|p| p.distance(c) < 7.0) {
            hit = Some(GraphHit::Keyframe(k.uuid));
        }
    }
    let px = x_of(app.anim.time);
    painter.line_segment(
        [Pos2::new(px, rect.top()), Pos2::new(px, rect.bottom())],
        Stroke::new(1.5, Color32::from_rgb(0x3e, 0x90, 0xff)),
    );

    // --- interaction ---
    if response.clicked() || response.drag_started() {
        let p = press.unwrap_or_default();
        match hit {
            Some(GraphHit::Keyframe(id)) => {
                if !app.anim.selected_keyframes.contains(&id) {
                    app.anim.selected_keyframes = vec![id];
                }
            }
            Some(GraphHit::Handle(..)) => {}
            None => {
                app.anim.selected_keyframes.clear();
                app.anim.time = anim.snap_time(t_of(p.x));
                app.anim.playing = false;
                app.changed();
            }
        }
        if response.drag_started() && hit.is_some() {
            let ids: Vec<Uuid> = match hit {
                Some(GraphHit::Handle(id, _)) => vec![id],
                _ => app.anim.selected_keyframes.clone(),
            };
            let originals = keyframes
                .iter()
                .filter(|k| ids.contains(&k.uuid))
                .map(|k| (k.uuid, k.time, app.anim.sampler.calc(k, axis, 0, k.time)))
                .collect();
            app.history
                .begin(&app.project, Aspects::default().with_animations());
            app.anim.graph_drag = Some(GraphDrag {
                start: p,
                originals,
                axis,
                handle: match hit {
                    Some(GraphHit::Handle(id, left)) => Some((id, left)),
                    _ => None,
                },
            });
            app.edit_label = match hit {
                Some(GraphHit::Handle(..)) => "Edit Bezier Handle".into(),
                _ => "Move Keyframes".into(),
            };
        }
    }
    if let Some(drag) = &app.anim.graph_drag {
        if let Some(p) = pointer {
            let dt = f64::from((p.x - drag.start.x) / px_per_s);
            let dv = -f64::from(p.y - drag.start.y) * v_per_px;
            let axis = drag.axis;
            let originals = drag.originals.clone();
            let handle = drag.handle;
            let a = &mut app.project.animations[index];
            let snapping = a.snapping.max(1.0);
            for (_, an) in &mut a.animators {
                for k in &mut an.keyframes {
                    let Some((_, t0, v0)) = originals.iter().find(|(u, ..)| *u == k.uuid) else {
                        continue;
                    };
                    if let Some((_, left)) = handle.filter(|(u, _)| *u == k.uuid) {
                        let p_time = x_to_time(p.x, area.left(), px_per_s) - k.time;
                        let p_value = (lo + f64::from(area.bottom() - p.y) * v_per_px) - v0;
                        let side = if left { "left" } else { "right" };
                        let mut ht = k.bezier_handle(&format!("bezier_{side}_time"));
                        let mut hv = k.bezier_handle(&format!("bezier_{side}_value"));
                        ht[axis] = if left {
                            p_time.min(0.0)
                        } else {
                            p_time.max(0.0)
                        };
                        hv[axis] = p_value;
                        k.extra
                            .insert(format!("bezier_{side}_time"), serde_json::json!(ht));
                        k.extra
                            .insert(format!("bezier_{side}_value"), serde_json::json!(hv));
                        continue;
                    }
                    if handle.is_some() {
                        continue;
                    }
                    k.time = (((t0 + dt) * snapping).round() / snapping).max(0.0);
                    if let Some(point) = k.data_points.first_mut() {
                        // Molang expressions keep their text; numbers move.
                        if point.values[axis].trim().is_empty()
                            || point.values[axis].trim().parse::<f64>().is_ok()
                        {
                            point.values[axis] = bb_core::animation::format_number(
                                ((v0 + dv) * 100.0).round() / 100.0,
                            );
                        }
                    }
                }
            }
            app.changed();
        }
        if !ui.input(|i| i.pointer.primary_down()) {
            app.anim.graph_drag = None;
            let label = std::mem::take(&mut app.edit_label);
            app.history.finish(&app.project, label, &Aspects::default());
        }
    }
}

fn x_to_time(x: f32, left: f32, px_per_s: f32) -> f64 {
    f64::from((x - left) / px_per_s)
}
