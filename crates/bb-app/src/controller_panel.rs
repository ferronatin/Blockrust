//! Animation controllers panel (Blockbench's `animation_controllers.js`):
//! a list of controllers, their states with animations, transitions and
//! scripts, and a live preview of the state machine in the viewport.

use bb_anim::controller::ControllerPreview;
use bb_anim::molang::Molang;
use bb_core::controller::{self, AnimationController, State, StateAnimation, Transition};
use bb_core::{Pose, Uuid};
use bb_history::Aspects;
use eframe::egui::{self, Color32, RichText};

use crate::app::BlockrustApp;

#[derive(Default)]
pub struct ControllerUi {
    pub selected: Option<Uuid>,
    pub preview: Option<ControllerPreview>,
    pub playing: bool,
    last_frame: Option<std::time::Instant>,
    molang: Molang,
    /// Show the effect lanes in the timeline.
    pub show_effects: bool,
}

fn placeholders(app: &BlockrustApp) -> String {
    app.project
        .extra
        .get("animation_variable_placeholders")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned()
}

fn selected_controller(app: &BlockrustApp, list: &[AnimationController]) -> Option<usize> {
    let id = app.anim.controllers.selected?;
    list.iter().position(|c| c.uuid == id)
}

/// Pose of the controller preview, when one is running.
pub fn preview_pose(app: &mut BlockrustApp) -> Option<Pose> {
    let preview = app.anim.controllers.preview.clone()?;
    let list = controller::load(&app.project);
    let c = &list[selected_controller(app, &list)?];
    let text = placeholders(app);
    let ui = &mut app.anim.controllers;
    Some(preview.pose(
        &app.project,
        c,
        &text,
        &mut app.anim.sampler,
        &mut ui.molang,
    ))
}

/// Advances the preview; called every frame in Animate mode.
pub fn tick(app: &mut BlockrustApp, ctx: &egui::Context) {
    if !app.anim.show_controllers || !app.anim.controllers.playing {
        app.anim.controllers.last_frame = None;
        return;
    }
    let now = std::time::Instant::now();
    let dt = app
        .anim
        .controllers
        .last_frame
        .map_or(0.0, |t| (now - t).as_secs_f64())
        .min(0.1);
    app.anim.controllers.last_frame = Some(now);
    let list = controller::load(&app.project);
    let Some(i) = selected_controller(app, &list) else {
        app.anim.controllers.playing = false;
        return;
    };
    let text = placeholders(app);
    let ui = &mut app.anim.controllers;
    let preview = ui
        .preview
        .get_or_insert_with(|| ControllerPreview::new(&list[i]));
    if let Some(state) = preview.step(&app.project, &list[i], &text, dt, &mut ui.molang) {
        app.status = format!("O controlador entrou no estado \"{state}\"");
    }
    app.changed();
    ctx.request_repaint();
}

/// Last segment of an animation name (`animation.fox.walk` → `walk`).
fn short_key(name: &str) -> String {
    name.rsplit('.').next().unwrap_or(name).to_owned()
}

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    let before = controller::load(&app.project);
    let mut list = before.clone();
    if app.anim.controllers.selected.is_none() || selected_controller(app, &list).is_none() {
        app.anim.controllers.selected = list.first().map(|c| c.uuid);
    }
    let animations: Vec<(String, String)> = app
        .project
        .animations
        .iter()
        .map(|a| (a.uuid.to_string(), a.name.clone()))
        .collect();

    ui.horizontal_top(|ui| {
        // ---- controller list and preview ----
        ui.vertical(|ui| {
            ui.set_width(230.0);
            ui.horizontal(|ui| {
                ui.strong("Controlador");
                if ui.small_button("+ Novo").clicked() {
                    let base = app
                        .project
                        .extra
                        .get("model_identifier")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("model")
                        .to_owned();
                    let c = AnimationController::new(&format!(
                        "controller.animation.{base}.new{}",
                        list.len() + 1
                    ));
                    app.anim.controllers.selected = Some(c.uuid);
                    list.push(c);
                }
                if let Some(i) = selected_controller(app, &list)
                    && ui.small_button("Apagar").clicked()
                {
                    list.remove(i);
                    app.anim.controllers.selected = list.first().map(|c| c.uuid);
                    app.anim.controllers.preview = None;
                }
            });
            if list.is_empty() {
                ui.weak("Nenhum controlador. Clique em + Novo.");
                return;
            }
            let current = selected_controller(app, &list).unwrap_or(0);
            egui::ComboBox::from_id_salt("controller_select")
                .width(220.0)
                .selected_text(list[current].name.clone())
                .show_ui(ui, |ui| {
                    for c in &list {
                        if ui
                            .selectable_label(
                                app.anim.controllers.selected == Some(c.uuid),
                                &c.name,
                            )
                            .clicked()
                        {
                            app.anim.controllers.selected = Some(c.uuid);
                            app.anim.controllers.preview = None;
                        }
                    }
                });
            let c = &mut list[current];
            ui.horizontal(|ui| {
                ui.label("Nome");
                ui.text_edit_singleline(&mut c.name);
            });
            ui.horizontal(|ui| {
                ui.label("Inicial");
                let initial_name = c.initial().map(|s| s.name.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("initial_state")
                    .selected_text(initial_name)
                    .show_ui(ui, |ui| {
                        for st in &c.states {
                            let id = st.uuid.to_string();
                            ui.selectable_value(&mut c.initial_state, id, &st.name);
                        }
                    });
            });
            ui.separator();
            ui.horizontal(|ui| {
                let playing = app.anim.controllers.playing;
                if ui
                    .button(if playing { "Parar" } else { "Pré-visualizar" })
                    .clicked()
                {
                    app.anim.controllers.playing = !playing;
                    if playing {
                        app.anim.controllers.preview = None;
                    } else {
                        app.anim.controllers.preview = Some(ControllerPreview::new(c));
                    }
                    app.changed();
                }
                if let Some(p) = &app.anim.controllers.preview
                    && let Some(st) = c.state(&p.state)
                {
                    ui.label(RichText::new(&st.name).color(Color32::from_rgb(0x5a, 0xd1, 0x4a)));
                    ui.monospace(format!("{:.1} s", p.state_time));
                }
            });
            ui.label("Variáveis para a pré-visualização:");
            let mut text = placeholders(app);
            if ui
                .add(
                    egui::TextEdit::multiline(&mut text)
                        .code_editor()
                        .desired_rows(3)
                        .desired_width(220.0)
                        .hint_text("q.is_moving = 1\nv.attack = math.mod(q.anim_time, 2) > 1"),
                )
                .changed()
            {
                app.project.extra.insert(
                    "animation_variable_placeholders".into(),
                    serde_json::Value::String(text),
                );
            }
        });
        ui.separator();

        // ---- states ----
        let Some(current) = selected_controller(app, &list) else {
            return;
        };
        let active = app
            .anim
            .controllers
            .preview
            .as_ref()
            .map(|p| p.state.clone());
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let state_names: Vec<(String, String)> = list[current]
                    .states
                    .iter()
                    .map(|s| (s.uuid.to_string(), s.name.clone()))
                    .collect();
                let mut remove: Option<usize> = None;
                let count = list[current].states.len();
                for (si, st) in list[current].states.iter_mut().enumerate() {
                    let is_active = active.as_deref() == Some(st.uuid.to_string().as_str());
                    let frame = egui::Frame::group(ui.style()).stroke(egui::Stroke::new(
                        if is_active { 2.0 } else { 1.0 },
                        if is_active {
                            Color32::from_rgb(0x5a, 0xd1, 0x4a)
                        } else {
                            Color32::from_gray(70)
                        },
                    ));
                    frame.show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(250.0);
                            state_card(ui, st, si, &animations, &state_names);
                            if count > 1 && ui.small_button("Apagar estado").clicked() {
                                remove = Some(si);
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    list[current].states.remove(i);
                }
                if ui.button("+ Estado").clicked() {
                    let n = list[current].states.len();
                    list[current].states.push(State::new(&format!("state_{n}")));
                }
            });
        });
    });

    if list != before {
        app.begin_edit(
            "Edit Animation Controller",
            Aspects::default().with_animations(),
        );
        controller::store(&mut app.project, &list);
        app.changed();
    }
}

fn state_card(
    ui: &mut egui::Ui,
    st: &mut State,
    si: usize,
    animations: &[(String, String)],
    states: &[(String, String)],
) {
    ui.horizontal(|ui| {
        ui.label("Estado");
        ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(190.0));
    });
    ui.label(RichText::new("Animações").strong());
    let mut remove = None;
    for (ai, a) in st.animations.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let name = animations
                .iter()
                .find(|(id, _)| *id == a.animation)
                .map_or_else(|| a.key.clone(), |(_, n)| n.clone());
            egui::ComboBox::from_id_salt(("state_anim", si, ai))
                .width(130.0)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (id, n) in animations {
                        if ui.selectable_label(a.animation == *id, n).clicked() {
                            a.animation = id.clone();
                            a.key = short_key(n);
                        }
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut a.blend_value)
                    .desired_width(70.0)
                    .hint_text("blend"),
            );
            if ui.small_button("x").clicked() {
                remove = Some(ai);
            }
        });
    }
    if let Some(i) = remove {
        st.animations.remove(i);
    }
    if ui.small_button("+ Animação").clicked() {
        let (id, name) = animations.first().cloned().unwrap_or_default();
        st.animations.push(StateAnimation {
            uuid: bb_core::new_uuid(),
            key: short_key(&name),
            animation: id,
            blend_value: String::new(),
        });
    }
    ui.label(RichText::new("Transições").strong());
    let mut remove = None;
    for (ti, t) in st.transitions.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let target = states
                .iter()
                .find(|(id, _)| *id == t.target)
                .map_or("?", |(_, n)| n.as_str());
            egui::ComboBox::from_id_salt(("transition", si, ti))
                .width(80.0)
                .selected_text(target)
                .show_ui(ui, |ui| {
                    for (id, n) in states {
                        ui.selectable_value(&mut t.target, id.clone(), n);
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut t.condition)
                    .desired_width(110.0)
                    .hint_text("q.is_moving"),
            );
            if ui.small_button("x").clicked() {
                remove = Some(ti);
            }
        });
    }
    if let Some(i) = remove {
        st.transitions.remove(i);
    }
    if ui.small_button("+ Transição").clicked() {
        let target = states
            .iter()
            .find(|(id, _)| *id != st.uuid.to_string())
            .map(|(id, _)| id.clone())
            .unwrap_or_default();
        st.transitions.push(Transition {
            uuid: bb_core::new_uuid(),
            target,
            condition: String::new(),
        });
    }
    egui::CollapsingHeader::new("Scripts e mesclagem")
        .id_salt(("state_more", si))
        .show(ui, |ui| {
            ui.label("Ao entrar");
            ui.add(
                egui::TextEdit::multiline(&mut st.on_entry)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(230.0),
            );
            ui.label("Ao sair");
            ui.add(
                egui::TextEdit::multiline(&mut st.on_exit)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(230.0),
            );
            ui.horizontal(|ui| {
                ui.label("Mesclagem");
                ui.add(
                    egui::DragValue::new(&mut st.blend_transition)
                        .range(0.0..=10.0)
                        .speed(0.01)
                        .suffix(" s"),
                );
                ui.checkbox(&mut st.blend_via_shortest_path, "caminho mais curto");
            });
        });
}
