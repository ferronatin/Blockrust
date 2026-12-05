use crate::outliner::{self, OutlinerNode};
use crate::{Element, Extra, Group, Texture, Uuid};

/// `.bbmodel` format version written by Blockrust (Blockbench 5.x).
pub const FORMAT_VERSION: &str = "5.0";

#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub format_version: String,
    /// Blockbench format id: `java_block`, `bedrock`, `free`, `modded_entity`, ...
    pub model_format: String,
    pub box_uv: bool,
    pub extra: Extra,
}

impl Default for Meta {
    fn default() -> Self {
        Meta {
            format_version: FORMAT_VERSION.into(),
            model_format: "free".into(),
            box_uv: false,
            extra: Extra::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resolution {
    pub width: f64,
    pub height: f64,
}

impl Default for Resolution {
    fn default() -> Self {
        Resolution {
            width: 16.0,
            height: 16.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Project {
    pub meta: Meta,
    pub name: String,
    pub resolution: Resolution,
    pub elements: Vec<Element>,
    pub groups: Vec<Group>,
    pub outliner: Vec<OutlinerNode>,
    pub textures: Vec<Texture>,
    pub animations: Vec<crate::Animation>,
    /// Top-level keys Blockrust does not handle yet (animations, collections,
    /// display settings, ...). Written back unchanged.
    pub extra: Extra,
}

/// Formats where groups act as bones and pass their transform to children
/// (`bone_rig: true` in Blockbench's format definitions).
pub const BONE_RIG_FORMATS: &[&str] = &[
    "free",
    "modded_entity",
    "optifine_entity",
    "optifine_part",
    "bedrock",
    "bedrock_block",
    "bedrock_old",
    "skin",
];

/// Formats that use Java-block style cube rotation (single axis, rescale).
pub const ROTATE_CUBES_FORMATS: &[&str] = &["java_block"];

/// Formats where each texture has its own UV size (`per_texture_uv_size`).
pub const PER_TEXTURE_UV_FORMATS: &[&str] = &["free", "image", "optifine_part", "optifine_entity"];

/// Formats that treat tall textures as animation strips (`animated_textures`).
pub const ANIMATED_TEXTURE_FORMATS: &[&str] = &["java_block", "bedrock_block"];

impl Project {
    /// UV space size used to map face UVs of `texture` (`getUVWidth/Height`).
    pub fn uv_size(&self, texture: Option<&Texture>) -> (f64, f64) {
        if let Some(t) = texture
            && PER_TEXTURE_UV_FORMATS.contains(&self.meta.model_format.as_str())
            && let (Some(w), Some(h)) = (t.uv_width, t.uv_height)
            && w > 0.0
            && h > 0.0
        {
            return (w, h);
        }
        (
            self.resolution.width.max(1.0),
            self.resolution.height.max(1.0),
        )
    }

    pub fn has_animated_textures(&self) -> bool {
        ANIMATED_TEXTURE_FORMATS.contains(&self.meta.model_format.as_str())
    }

    pub fn new(model_format: &str) -> Project {
        let mut p = Project::default();
        p.meta.model_format = model_format.into();
        p.meta.box_uv = model_format != "java_block";
        p.name = "unnamed".into();
        p
    }

    pub fn is_bone_rig(&self) -> bool {
        BONE_RIG_FORMATS.contains(&self.meta.model_format.as_str())
    }

    pub fn rotates_cubes_like_java(&self) -> bool {
        ROTATE_CUBES_FORMATS.contains(&self.meta.model_format.as_str())
    }

    pub fn element_index(&self, uuid: Uuid) -> Option<usize> {
        self.elements.iter().position(|e| e.uuid() == uuid)
    }

    pub fn element(&self, uuid: Uuid) -> Option<&Element> {
        self.elements.iter().find(|e| e.uuid() == uuid)
    }

    pub fn element_mut(&mut self, uuid: Uuid) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.uuid() == uuid)
    }

    pub fn group_index(&self, uuid: Uuid) -> Option<usize> {
        self.groups.iter().position(|g| g.uuid == uuid)
    }

    pub fn group(&self, uuid: Uuid) -> Option<&Group> {
        self.groups.iter().find(|g| g.uuid == uuid)
    }

    pub fn group_mut(&mut self, uuid: Uuid) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.uuid == uuid)
    }

    pub fn texture(&self, uuid: Uuid) -> Option<&Texture> {
        self.textures.iter().find(|t| t.uuid == uuid)
    }

    /// Name of an element or group.
    pub fn node_name(&self, uuid: Uuid) -> Option<&str> {
        if let Some(e) = self.element(uuid) {
            return Some(e.name());
        }
        self.group(uuid).map(|g| g.name.as_str())
    }

    /// Children list of `parent`, or the root list when `parent` is `None`
    /// or not a group.
    fn children_of_mut(&mut self, parent: Option<Uuid>) -> &mut Vec<OutlinerNode> {
        let group = parent.filter(|p| {
            outliner::find(&self.outliner, *p)
                .is_some_and(|n| matches!(n, OutlinerNode::Group { .. }))
        });
        match group {
            Some(p) => match outliner::find_mut(&mut self.outliner, p) {
                Some(OutlinerNode::Group {
                    children, is_open, ..
                }) => {
                    *is_open = true;
                    children
                }
                _ => unreachable!("checked above"),
            },
            None => &mut self.outliner,
        }
    }

    /// Adds an element at the end of `parent` (or of the root).
    pub fn add_element(&mut self, element: Element, parent: Option<Uuid>) -> Uuid {
        let uuid = element.uuid();
        self.elements.push(element);
        self.children_of_mut(parent)
            .push(OutlinerNode::Element(uuid));
        uuid
    }

    /// Adds an (empty) group at the end of `parent` (or of the root).
    pub fn add_group(&mut self, group: Group, parent: Option<Uuid>) -> Uuid {
        let uuid = group.uuid;
        self.groups.push(group);
        self.children_of_mut(parent).push(OutlinerNode::Group {
            uuid,
            is_open: true,
            children: Vec::new(),
        });
        uuid
    }

    /// Removes an element or group with its whole subtree.
    pub fn remove_node(&mut self, uuid: Uuid) {
        let Some(node) = outliner::remove(&mut self.outliner, uuid) else {
            return;
        };
        let gone: std::collections::HashSet<Uuid> =
            outliner::subtree_uuids(&node).into_iter().collect();
        self.elements.retain(|e| !gone.contains(&e.uuid()));
        self.groups.retain(|g| !gone.contains(&g.uuid));
    }

    /// Parent group of a node, if any.
    pub fn parent_of(&self, uuid: Uuid) -> Option<Uuid> {
        outliner::ancestors(&self.outliner, uuid).and_then(|a| a.last().copied())
    }

    /// Moves `uuid` into `new_parent` at `index` (`None` = root). Refuses to
    /// move a group into its own subtree.
    pub fn move_node(
        &mut self,
        uuid: Uuid,
        new_parent: Option<Uuid>,
        index: Option<usize>,
    ) -> bool {
        if let Some(p) = new_parent {
            if p == uuid {
                return false;
            }
            if let Some(node) = outliner::find(&self.outliner, uuid)
                && outliner::subtree_uuids(node).contains(&p)
            {
                return false;
            }
        }
        let Some(node) = outliner::remove(&mut self.outliner, uuid) else {
            return false;
        };
        let list = self.children_of_mut(new_parent);
        let at = index.unwrap_or(list.len()).min(list.len());
        list.insert(at, node);
        true
    }

    /// Makes sure every element and group appears once in the outliner,
    /// appending orphans to the root like Blockbench's `loadJSON` does.
    pub fn repair_outliner(&mut self) {
        let mut seen = std::collections::HashSet::new();
        outliner::visit(&self.outliner, &mut |n, _| {
            seen.insert(n.uuid());
        });
        for g in &self.groups {
            if !seen.contains(&g.uuid) {
                self.outliner.push(OutlinerNode::Group {
                    uuid: g.uuid,
                    is_open: false,
                    children: Vec::new(),
                });
            }
        }
        for e in &self.elements {
            if !seen.contains(&e.uuid()) {
                self.outliner.push(OutlinerNode::Element(e.uuid()));
            }
        }
    }

    /// Axis-aligned bounds of all visible cubes in world space.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut min = [f32::MAX; 3];
        let mut max = [f32::MIN; 3];
        let mut any = false;
        let transforms = crate::transform::TransformCache::new(self);
        let mut add = |w: glam::Vec3| {
            for i in 0..3 {
                min[i] = min[i].min(w[i]);
                max[i] = max[i].max(w[i]);
            }
            any = true;
        };
        for e in &self.elements {
            match e {
                crate::Element::Cube(cube) if cube.visibility => {
                    let m = transforms.cube_matrix(cube);
                    for p in crate::transform::cube_corners(cube) {
                        add(m.transform_point3(p));
                    }
                }
                crate::Element::Mesh(mesh) if mesh.visibility => {
                    let m = transforms.mesh_matrix(mesh);
                    for (_, p) in &mesh.vertices {
                        add(m.transform_point3(glam::Vec3::new(
                            p[0] as f32,
                            p[1] as f32,
                            p[2] as f32,
                        )));
                    }
                }
                _ => {}
            }
        }
        any.then_some((min, max))
    }
}
