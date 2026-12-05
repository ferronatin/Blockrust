//! Properties of the selected element or group (Blockbench's "Element" panel).

use bb_core::{Uuid, Vec3d};
use bb_history::Aspects;
use eframe::egui::{self, Color32, DragValue, RichText};

use crate::app::BlockrustApp;

const AXIS: [(&str, Color32); 3] = [
    ("X", Color32::from_rgb(0xf5, 0x3d, 0x4f)),
    ("Y", Color32::from_rgb(0x4c, 0xd9, 0x5d)),
    ("Z", Color32::from_rgb(0x3d, 0x8b, 0xf5)),
];

/// Removes floating point noise such as 14.500000000000002 left by dragging.
fn tidy(v: f64) -> f64 {
    (v * 1e5).round() / 1e5
}

fn vec3(ui: &mut egui::Ui, v: &mut Vec3d, speed: f64) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (i, (label, color)) in AXIS.iter().enumerate() {
            ui.label(RichText::new(*label).color(*color).small());
            if ui
                .add(
                    DragValue::new(&mut v[i])
                        .speed(speed)
                        .max_decimals(4)
                        .min_decimals(0),
                )
                .changed()
            {
                v[i] = tidy(v[i]);
                changed = true;
            }
        }
    });
    changed
}

pub fn show(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    match app.selection.as_slice() {
        [] => {
            ui.weak("Nada selecionado. Clique num cubo no visualizador ou no organizador.");
            project_props(app, ui);
        }
        [one] => {
            let id = *one;
            if app
                .project
                .element(id)
                .is_some_and(|e| e.as_cube().is_some())
            {
                cube_props(app, ui, id);
            } else if app
                .project
                .element(id)
                .is_some_and(|e| e.as_mesh().is_some())
            {
                mesh_props(app, ui, id);
            } else if app.project.group(id).is_some() {
                group_props(app, ui, id);
            } else if crate::anim_panel::is_null_object(app, id) {
                null_object_props(app, ui, id);
            } else if let Some(e) = app.project.element(id) {
                ui.label(format!("{} ({})", e.name(), e.kind()));
                ui.weak(
                    "Este tipo de elemento ainda não pode ser editado. Ele é mantido ao salvar.",
                );
            }
        }
        many => {
            ui.label(format!("{} items selected", many.len()));
        }
    }
}

fn project_props(app: &mut BlockrustApp, ui: &mut egui::Ui) {
    ui.add_space(8.0);
    ui.strong("Projeto");
    let mut name = app.project.name.clone();
    let mut res = [app.project.resolution.width, app.project.resolution.height];
    let mut box_uv = app.project.meta.box_uv;
    let mut changed = false;
    egui::Grid::new("project_props")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Nome");
            changed |= ui.text_edit_singleline(&mut name).changed();
            ui.end_row();
            ui.label("Formato");
            ui.label(&app.project.meta.model_format);
            ui.end_row();
            ui.label("Tamanho da textura");
            ui.horizontal(|ui| {
                changed |= ui
                    .add(DragValue::new(&mut res[0]).range(1.0..=4096.0).speed(1))
                    .changed();
                ui.label("×");
                changed |= ui
                    .add(DragValue::new(&mut res[1]).range(1.0..=4096.0).speed(1))
                    .changed();
            });
            ui.end_row();
            ui.label("Box UV");
            changed |= ui.checkbox(&mut box_uv, "").changed();
            ui.end_row();
        });
    if changed {
        app.begin_edit("Project Settings", Aspects::default().with_project());
        app.project.name = name;
        app.project.resolution.width = res[0];
        app.project.resolution.height = res[1];
        app.project.meta.box_uv = box_uv;
        app.changed();
    }
}

#[allow(clippy::needless_range_loop)] // the three axes are clearer as indices
fn cube_props(app: &mut BlockrustApp, ui: &mut egui::Ui, id: Uuid) {
    let Some(before) = app.project.element(id).and_then(|e| e.as_cube()).cloned() else {
        return;
    };
    let mut c = before.clone();
    let java = app.project.rotates_cubes_like_java();

    egui::Grid::new("cube_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Nome");
            ui.text_edit_singleline(&mut c.name);
            ui.end_row();

            ui.label("Tamanho");
            let mut size = c.size();
            if vec3(ui, &mut size, 0.1) {
                for i in 0..3 {
                    c.to[i] = tidy(c.from[i] + size[i]);
                }
            }
            ui.end_row();

            ui.label("Posição");
            let mut pos = c.from;
            if vec3(ui, &mut pos, 0.1) {
                // Moving the cube carries its pivot along, like the move tool.
                for i in 0..3 {
                    let d = pos[i] - c.from[i];
                    c.from[i] = tidy(c.from[i] + d);
                    c.to[i] = tidy(c.to[i] + d);
                    c.origin[i] = tidy(c.origin[i] + d);
                }
            }
            ui.end_row();

            ui.label("Pivô");
            vec3(ui, &mut c.origin, 0.1);
            ui.end_row();

            ui.label("Rotação");
            vec3(ui, &mut c.rotation, if java { 22.5 / 10.0 } else { 0.5 });
            ui.end_row();

            ui.label("Aumentar");
            if ui
                .add(DragValue::new(&mut c.inflate).speed(0.05).max_decimals(4))
                .changed()
            {
                c.inflate = tidy(c.inflate);
            }
            ui.end_row();

            ui.label("Opções");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut c.box_uv, "Box UV");
                ui.checkbox(&mut c.mirror_uv, "Espelhar UV");
                ui.checkbox(&mut c.shade, "Sombrear");
                if java {
                    ui.checkbox(&mut c.rescale, "Redimensionar");
                }
            });
            ui.end_row();

            if c.box_uv {
                ui.label("Deslocamento UV");
                ui.horizontal(|ui| {
                    ui.add(DragValue::new(&mut c.uv_offset[0]).speed(0.2));
                    ui.add(DragValue::new(&mut c.uv_offset[1]).speed(0.2));
                });
                ui.end_row();
            }
        });

    if java && c.rotation != before.rotation {
        // Java block models only allow one axis and multiples of 22.5°
        // between -45 and 45 (Blockbench enforces this too).
        let changed_axis = (0..3)
            .find(|i| c.rotation[*i] != before.rotation[*i])
            .unwrap_or(0);
        for i in 0..3 {
            if i != changed_axis {
                c.rotation[i] = 0.0;
            }
        }
        let v = c.rotation[changed_axis].clamp(-45.0, 45.0);
        c.rotation[changed_axis] = (v / 22.5).round() * 22.5;
    }

    if c != before {
        app.begin_edit("Change Element", Aspects::elements([id]));
        if let Some(target) = app.project.element_mut(id).and_then(|e| e.as_cube_mut()) {
            *target = c;
        }
        app.changed();
    }
}

fn group_props(app: &mut BlockrustApp, ui: &mut egui::Ui, id: Uuid) {
    let Some(before) = app.project.group(id).cloned() else {
        return;
    };
    let mut g = before.clone();
    egui::Grid::new("group_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Nome");
            ui.text_edit_singleline(&mut g.name);
            ui.end_row();
            ui.label("Pivô");
            vec3(ui, &mut g.origin, 0.1);
            ui.end_row();
            ui.label("Rotação");
            vec3(ui, &mut g.rotation, 0.5);
            ui.end_row();
        });
    if !app.project.is_bone_rig() {
        ui.weak("Neste formato os grupos são pastas: pivô e rotação não movem os cubos.");
    }
    if g != before {
        app.begin_edit("Change Group", Aspects::groups([id]));
        if let Some(target) = app.project.group_mut(id) {
            *target = g;
        }
        app.changed();
    }
}

fn mesh_props(app: &mut BlockrustApp, ui: &mut egui::Ui, id: Uuid) {
    let Some(before) = app.project.element(id).and_then(|e| e.as_mesh()).cloned() else {
        return;
    };
    let mut m = before.clone();
    egui::Grid::new("mesh_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Nome");
            ui.text_edit_singleline(&mut m.name);
            ui.end_row();
            ui.label("Pivô");
            vec3(ui, &mut m.origin, 0.1);
            ui.end_row();
            ui.label("Rotação");
            vec3(ui, &mut m.rotation, 0.5);
            ui.end_row();
            ui.label("Sombreamento");
            egui::ComboBox::from_id_salt("mesh_shading")
                .selected_text(&m.shading)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.shading, "flat".to_string(), "flat");
                    ui.selectable_value(&mut m.shading, "smooth".to_string(), "smooth");
                });
            ui.end_row();
            ui.label("Geometria");
            ui.label(format!(
                "{} vertices · {} faces",
                m.vertices.len(),
                m.faces.len()
            ));
            ui.end_row();
        });

    // Mesh edit mode: move the selected vertices numerically.
    if let Some(edit) = app.mesh_edit.clone().filter(|e| e.mesh == id) {
        ui.add_space(6.0);
        ui.strong("Modo de edição");
        ui.label(format!(
            "{} vertices · {} edges · {} faces selected",
            edit.vertices.len(),
            edit.edges.len(),
            edit.faces.len()
        ));
        if let Some(center) = m.center_of(edit.vertices.iter().map(String::as_str)) {
            let mut c = center.to_array();
            ui.horizontal(|ui| {
                ui.label("Centro");
                if vec3(ui, &mut c, 0.1) {
                    let delta = [c[0] - center.x, c[1] - center.y, c[2] - center.z];
                    m.translate_vertices(&edit.vertices, delta);
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Extrudar").on_hover_text("Shift+E").clicked() {
                app.extrude_selected_faces();
            }
            if ui
                .button("Corte em loop")
                .on_hover_text("Ctrl+R: selecione uma aresta antes")
                .clicked()
            {
                app.loop_cut_selected();
            }
            if ui
                .button("Bisturi")
                .on_hover_text("K: selecione dois vértices de uma face")
                .clicked()
            {
                app.knife_selected();
            }
            if ui.button("Apagar").on_hover_text("Del").clicked() {
                app.delete_mesh_selection();
            }
        });
        if app.project.element(id).and_then(|e| e.as_mesh()) != Some(&before) {
            return; // a button above already changed the mesh
        }
    } else {
        ui.weak("Pressione Tab para editar vértices e faces.");
    }

    if m != before {
        app.begin_edit("Change Mesh", Aspects::elements([id]));
        if let Some(target) = app.project.element_mut(id).and_then(|e| e.as_mesh_mut()) {
            *target = m;
        }
        app.changed();
    }
}

fn null_object_props(app: &mut BlockrustApp, ui: &mut egui::Ui, id: Uuid) {
    let Some(bb_core::Element::Other(before)) = app.project.element(id).cloned() else {
        return;
    };
    let mut o = before.clone();
    ui.label(RichText::new("Objeto nulo").strong());
    egui::Grid::new("null_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label("Nome");
            let mut name = o.name.clone();
            if ui.text_edit_singleline(&mut name).changed() {
                o.name = name.clone();
                o.data.insert("name".into(), serde_json::json!(name));
            }
            ui.end_row();
            ui.label("Posição");
            let mut p = o.position();
            if vec3(ui, &mut p, 0.1) {
                o.set_position(p);
            }
            ui.end_row();
        });
    if o != before {
        app.begin_edit("Change Null Object", Aspects::elements([id]));
        if let Some(target) = app.project.element_mut(id) {
            *target = bb_core::Element::Other(o);
        }
        app.changed();
    }
    null_object_settings(app, ui, id);
}

/// IK settings of a null object: target, source, pole and rotation lock.
pub fn null_object_settings(app: &mut BlockrustApp, ui: &mut egui::Ui, id: Uuid) {
    let Some(bb_core::Element::Other(before)) = app.project.element(id).cloned() else {
        return;
    };
    let mut o = before.clone();
    // Candidates: bones, plus locators and other null objects for target/pole.
    let groups: Vec<(String, String)> = app
        .project
        .groups
        .iter()
        .map(|g| (g.uuid.to_string(), g.name.clone()))
        .collect();
    let points: Vec<(String, String)> = app
        .project
        .elements
        .iter()
        .filter_map(|e| match e {
            bb_core::Element::Other(x)
                if x.uuid != id && (x.kind == "locator" || x.kind == "null_object") =>
            {
                Some((x.uuid.to_string(), x.name.clone()))
            }
            _ => None,
        })
        .collect();
    let pick = |ui: &mut egui::Ui,
                o: &mut bb_core::OtherElement,
                key: &str,
                label: &str,
                with_points: bool| {
        ui.label(label);
        let current = o.str_field(key).to_owned();
        let shown = groups
            .iter()
            .chain(points.iter())
            .find(|(u, _)| *u == current)
            .map_or("Nenhum", |(_, n)| n.as_str())
            .to_owned();
        egui::ComboBox::from_id_salt(("ik", key))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui.selectable_label(current.is_empty(), "Nenhum").clicked() {
                    o.set_str_field(key, "");
                }
                let list = groups.iter().chain(points.iter().filter(|_| with_points));
                for (u, n) in list {
                    if ui.selectable_label(current == *u, n).clicked() {
                        o.set_str_field(key, u);
                    }
                }
            });
        ui.end_row();
    };
    ui.add_space(4.0);
    ui.label(RichText::new("Cinemática inversa").strong());
    egui::Grid::new("ik_props")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            pick(ui, &mut o, "ik_target", "Alvo IK", true);
            pick(ui, &mut o, "ik_source", "Origem IK", false);
            pick(ui, &mut o, "ik_pole", "Polo", true);
            ui.label("Travar rotação");
            let mut lock = o.bool_field("lock_ik_target_rotation");
            if ui.checkbox(&mut lock, "manter rotação do alvo").changed() {
                o.data
                    .insert("lock_ik_target_rotation".into(), serde_json::json!(lock));
            }
            ui.end_row();
        });
    ui.weak("Anime a posição do objeto nulo: a cadeia da origem (ou do pai do objeto nulo) até o alvo o segue.");
    if o != before {
        app.begin_edit("Change IK", Aspects::elements([id]));
        if let Some(target) = app.project.element_mut(id) {
            *target = bb_core::Element::Other(o);
        }
        app.changed();
    }
}
