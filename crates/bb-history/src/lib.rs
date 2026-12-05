//! Undo/redo, modelled after Blockbench's `Undo.initEdit` / `Undo.finishEdit`
//! (`js/undo.js`): an edit declares which *aspects* of the project it will
//! touch, the history copies only those before and after, and undo/redo swap
//! them back in. Untouched elements are never copied, so the cost of an edit
//! depends on what it changes, not on the project size.

use bb_core::outliner::OutlinerNode;
use bb_core::project::{Meta, Resolution};
use bb_core::{Animation, Element, Group, Project, Texture, Uuid};

/// The parts of a project an edit may change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aspects {
    pub elements: Vec<Uuid>,
    pub groups: Vec<Uuid>,
    pub outliner: bool,
    pub textures: bool,
    /// Name, meta and resolution.
    pub project: bool,
    /// The animation list (keyframes, timing).
    pub animations: bool,
}

impl Aspects {
    pub fn elements(uuids: impl IntoIterator<Item = Uuid>) -> Self {
        Aspects {
            elements: uuids.into_iter().collect(),
            ..Default::default()
        }
    }

    pub fn groups(uuids: impl IntoIterator<Item = Uuid>) -> Self {
        Aspects {
            groups: uuids.into_iter().collect(),
            ..Default::default()
        }
    }

    /// Elements, groups and outliner of everything listed: what adding,
    /// removing or moving nodes needs.
    pub fn structure(
        elements: impl IntoIterator<Item = Uuid>,
        groups: impl IntoIterator<Item = Uuid>,
    ) -> Self {
        Aspects {
            elements: elements.into_iter().collect(),
            groups: groups.into_iter().collect(),
            outliner: true,
            ..Default::default()
        }
    }

    pub fn with_outliner(mut self) -> Self {
        self.outliner = true;
        self
    }

    pub fn with_textures(mut self) -> Self {
        self.textures = true;
        self
    }

    pub fn with_project(mut self) -> Self {
        self.project = true;
        self
    }

    pub fn with_animations(mut self) -> Self {
        self.animations = true;
        self
    }

    fn merge(&mut self, other: &Aspects) {
        for u in &other.elements {
            if !self.elements.contains(u) {
                self.elements.push(*u);
            }
        }
        for u in &other.groups {
            if !self.groups.contains(u) {
                self.groups.push(*u);
            }
        }
        self.outliner |= other.outliner;
        self.textures |= other.textures;
        self.project |= other.project;
        self.animations |= other.animations;
    }
}

/// Copies of the touched parts. `None` inside the element/group lists means
/// "did not exist".
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    elements: Vec<(Uuid, Option<(usize, Element)>)>,
    groups: Vec<(Uuid, Option<(usize, Group)>)>,
    outliner: Option<Vec<OutlinerNode>>,
    textures: Option<Vec<Texture>>,
    /// Name, meta, resolution, and the display settings and palette kept in `extra`.
    project: Option<ProjectFields>,
    /// Animations, plus the animation controllers (kept as JSON in `extra`).
    animations: Option<(Vec<Animation>, Option<serde_json::Value>)>,
}

/// Name, meta, resolution, `display` and `palette` of a project.
type ProjectFields = (
    String,
    Meta,
    Resolution,
    Option<serde_json::Value>,
    Option<serde_json::Value>,
);

impl Snapshot {
    fn capture(project: &Project, aspects: &Aspects) -> Snapshot {
        Snapshot {
            elements: aspects
                .elements
                .iter()
                .map(|u| {
                    (
                        *u,
                        project
                            .element_index(*u)
                            .map(|i| (i, project.elements[i].clone())),
                    )
                })
                .collect(),
            groups: aspects
                .groups
                .iter()
                .map(|u| {
                    (
                        *u,
                        project
                            .group_index(*u)
                            .map(|i| (i, project.groups[i].clone())),
                    )
                })
                .collect(),
            outliner: aspects.outliner.then(|| project.outliner.clone()),
            textures: aspects.textures.then(|| project.textures.clone()),
            project: aspects.project.then(|| {
                (
                    project.name.clone(),
                    project.meta.clone(),
                    project.resolution,
                    project.extra.get("display").cloned(),
                    project.extra.get("palette").cloned(),
                )
            }),
            animations: aspects.animations.then(|| {
                (
                    project.animations.clone(),
                    project.extra.get("animation_controllers").cloned(),
                )
            }),
        }
    }

    fn restore(&self, project: &mut Project) {
        restore_list(&mut project.elements, &self.elements, Element::uuid);
        restore_list(&mut project.groups, &self.groups, |g| g.uuid);
        if let Some(o) = &self.outliner {
            project.outliner = o.clone();
        }
        if let Some(t) = &self.textures {
            project.textures = t.clone();
        }
        if let Some((name, meta, res, display, palette)) = &self.project {
            project.name = name.clone();
            project.meta = meta.clone();
            project.resolution = *res;
            for (key, value) in [("display", display), ("palette", palette)] {
                match value {
                    Some(v) => {
                        project.extra.insert(key.into(), v.clone());
                    }
                    None => {
                        project.extra.remove(key);
                    }
                }
            }
        }
        if let Some((a, controllers)) = &self.animations {
            project.animations = a.clone();
            match controllers {
                Some(c) => {
                    project
                        .extra
                        .insert("animation_controllers".into(), c.clone());
                }
                None => {
                    project.extra.remove("animation_controllers");
                }
            }
        }
    }
}

fn restore_list<T: Clone>(
    list: &mut Vec<T>,
    saved: &[(Uuid, Option<(usize, T)>)],
    id: impl Fn(&T) -> Uuid,
) {
    list.retain(|item| !saved.iter().any(|(u, _)| *u == id(item)));
    let mut present: Vec<&(usize, T)> = saved.iter().filter_map(|(_, s)| s.as_ref()).collect();
    present.sort_by_key(|(i, _)| *i);
    for (i, item) in present {
        let at = (*i).min(list.len());
        list.insert(at, item.clone());
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub label: String,
    id: u64,
    before: Snapshot,
    after: Snapshot,
}

#[derive(Debug)]
struct Pending {
    aspects: Aspects,
    before: Snapshot,
}

#[derive(Debug)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    pending: Option<Pending>,
    limit: usize,
    next_id: u64,
    /// Id of the entry on top of the undo stack when the project was saved
    /// (0 = empty stack).
    saved_id: Option<u64>,
}

impl Default for History {
    fn default() -> Self {
        History::new(256)
    }
}

impl History {
    /// `limit` = how many steps are kept (Blockbench's "Undo limit" setting).
    pub fn new(limit: usize) -> History {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            limit: limit.max(1),
            next_id: 1,
            saved_id: Some(0),
        }
    }

    /// Starts an edit. Must be followed by [`History::finish`] or [`History::cancel`].
    /// Calling it while an edit is open is ignored, so a drag that spans many
    /// frames can call it every frame.
    pub fn begin(&mut self, project: &Project, aspects: Aspects) {
        if self.pending.is_some() {
            return;
        }
        let before = Snapshot::capture(project, &aspects);
        self.pending = Some(Pending { aspects, before });
    }

    pub fn is_editing(&self) -> bool {
        self.pending.is_some()
    }

    /// Closes the open edit. `added` lists parts that did not exist when the
    /// edit began (new elements or groups). Returns `false` if nothing changed.
    pub fn finish(&mut self, project: &Project, label: impl Into<String>, added: &Aspects) -> bool {
        let Some(mut pending) = self.pending.take() else {
            return false;
        };
        // Parts first mentioned now did not exist before.
        for u in &added.elements {
            if !pending.aspects.elements.contains(u) {
                pending.before.elements.push((*u, None));
            }
        }
        for u in &added.groups {
            if !pending.aspects.groups.contains(u) {
                pending.before.groups.push((*u, None));
            }
        }
        // Only element and group lists can grow after `begin`: the state of
        // the outliner, textures or project fields before the edit is known
        // only if they were declared up front.
        let mut aspects = pending.aspects.clone();
        aspects.merge(&Aspects {
            elements: added.elements.clone(),
            groups: added.groups.clone(),
            ..Default::default()
        });
        let after = Snapshot::capture(project, &aspects);
        if after == pending.before {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.undo.push(Entry {
            label: label.into(),
            id,
            before: pending.before,
            after,
        });
        self.redo.clear();
        if self.undo.len() > self.limit {
            let dropped = self.undo.remove(0);
            if self.saved_id == Some(dropped.id) {
                self.saved_id = None;
            }
        }
        true
    }

    /// Throws away the open edit and restores the state from [`History::begin`].
    pub fn cancel(&mut self, project: &mut Project) {
        if let Some(p) = self.pending.take() {
            p.before.restore(project);
        }
    }

    /// Records a complete edit in one call.
    pub fn edit<R>(
        &mut self,
        project: &mut Project,
        label: &str,
        aspects: Aspects,
        f: impl FnOnce(&mut Project) -> (R, Aspects),
    ) -> R {
        self.begin(project, aspects);
        let (result, added) = f(project);
        self.finish(project, label, &added);
        result
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }

    /// Undoes the last edit and returns its label.
    pub fn undo(&mut self, project: &mut Project) -> Option<String> {
        self.cancel(project);
        let entry = self.undo.pop()?;
        entry.before.restore(project);
        let label = entry.label.clone();
        self.redo.push(entry);
        Some(label)
    }

    /// Redoes the last undone edit and returns its label.
    pub fn redo(&mut self, project: &mut Project) -> Option<String> {
        self.cancel(project);
        let entry = self.redo.pop()?;
        entry.after.restore(project);
        let label = entry.label.clone();
        self.undo.push(entry);
        Some(label)
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// Call after saving the project.
    pub fn mark_saved(&mut self) {
        self.saved_id = Some(self.undo.last().map_or(0, |e| e.id));
    }

    /// `true` when the project differs from the last save.
    pub fn is_dirty(&self) -> bool {
        self.saved_id != Some(self.undo.last().map_or(0, |e| e.id))
    }

    pub fn clear(&mut self) {
        *self = History::new(self.limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::Cube;

    fn project_with_cube() -> (Project, Uuid) {
        let mut p = Project::new("free");
        let id = p.add_element(Element::Cube(Cube::default()), None);
        (p, id)
    }

    #[test]
    fn undo_redo_property_change() {
        let (mut p, id) = project_with_cube();
        let mut h = History::default();
        h.begin(&p, Aspects::elements([id]));
        p.element_mut(id).unwrap().as_cube_mut().unwrap().from = [1.0, 2.0, 3.0];
        assert!(h.finish(&p, "Move", &Aspects::default()));
        assert!(h.is_dirty());

        assert_eq!(h.undo(&mut p).as_deref(), Some("Move"));
        assert_eq!(p.element(id).unwrap().as_cube().unwrap().from, [0.0; 3]);
        assert_eq!(h.redo(&mut p).as_deref(), Some("Move"));
        assert_eq!(
            p.element(id).unwrap().as_cube().unwrap().from,
            [1.0, 2.0, 3.0]
        );
    }

    #[test]
    fn unchanged_edit_is_not_recorded() {
        let (p, id) = project_with_cube();
        let mut h = History::default();
        h.begin(&p, Aspects::elements([id]));
        assert!(!h.finish(&p, "Nothing", &Aspects::default()));
        assert!(!h.can_undo());
        assert!(!h.is_dirty());
    }

    #[test]
    fn undo_add_and_delete() {
        let (mut p, first) = project_with_cube();
        let mut h = History::default();

        let new = h.edit(&mut p, "Add Cube", Aspects::structure([], []), |p| {
            let id = p.add_element(Element::Cube(Cube::default()), None);
            (id, Aspects::elements([id]))
        });
        assert_eq!(p.elements.len(), 2);

        h.edit(&mut p, "Delete", Aspects::structure([first], []), |p| {
            p.remove_node(first);
            ((), Aspects::default())
        });
        assert_eq!(p.elements.len(), 1);
        assert_eq!(p.elements[0].uuid(), new);

        h.undo(&mut p);
        assert_eq!(p.elements.len(), 2);
        assert_eq!(
            p.elements[0].uuid(),
            first,
            "deleted element returns to its index"
        );
        assert_eq!(p.outliner.len(), 2);

        h.undo(&mut p);
        assert_eq!(p.elements.len(), 1);
        assert_eq!(p.outliner.len(), 1);

        h.redo(&mut p);
        h.redo(&mut p);
        assert_eq!(p.elements.len(), 1);
        assert_eq!(p.elements[0].uuid(), new);
    }

    #[test]
    fn saved_marker_and_limit() {
        let (mut p, id) = project_with_cube();
        let mut h = History::new(2);
        for i in 0..3 {
            h.begin(&p, Aspects::elements([id]));
            p.element_mut(id).unwrap().as_cube_mut().unwrap().inflate = i as f64 + 1.0;
            h.finish(&p, "Inflate", &Aspects::default());
            if i == 1 {
                h.mark_saved();
            }
        }
        assert_eq!(h.undo_len(), 2);
        assert!(h.is_dirty());
        h.undo(&mut p);
        assert!(!h.is_dirty());
        assert_eq!(p.element(id).unwrap().as_cube().unwrap().inflate, 2.0);
    }

    #[test]
    fn undo_animation_edit() {
        let (mut p, _) = project_with_cube();
        let mut h = History::default();
        h.edit(
            &mut p,
            "New Animation",
            Aspects::default().with_animations(),
            |p| {
                p.animations.push(Animation::default());
                ((), Aspects::default())
            },
        );
        assert_eq!(p.animations.len(), 1);
        h.undo(&mut p);
        assert!(p.animations.is_empty());
        h.redo(&mut p);
        assert_eq!(p.animations.len(), 1);
    }

    #[test]
    fn cancel_restores() {
        let (mut p, id) = project_with_cube();
        let mut h = History::default();
        h.begin(&p, Aspects::elements([id]).with_project());
        p.name = "changed".into();
        p.element_mut(id).unwrap().set_name("renamed".into());
        h.cancel(&mut p);
        assert_eq!(p.name, "unnamed");
        assert_eq!(p.element(id).unwrap().name(), "cube");
    }
}
