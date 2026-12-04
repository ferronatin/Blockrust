//! World transforms, following Blockbench's `NodePreviewController.updateTransform`
//! and the cube preview controller.

use glam::{EulerRot, Mat4, Quat, Vec3};

use crate::{Cube, Project, Uuid, Vec3d};

fn v(a: Vec3d) -> Vec3 {
    Vec3::new(a[0] as f32, a[1] as f32, a[2] as f32)
}

/// Rotation for Blockbench's degree arrays. Blockbench uses three.js Euler
/// order `ZYX`, i.e. the matrix `Rz * Ry * Rx`.
pub fn rotation_quat(deg: Vec3d) -> Quat {
    Quat::from_euler(
        EulerRot::ZYX,
        (deg[2] as f32).to_radians(),
        (deg[1] as f32).to_radians(),
        (deg[0] as f32).to_radians(),
    )
}

fn rescale_factor(angle: f64) -> f32 {
    let mut a = angle.abs();
    if a > 45.0 {
        a = 90.0 - a;
    }
    (1.0 / a.to_radians().cos()) as f32
}

/// World matrix of a group (bone), including all parent bones.
pub fn group_matrix(project: &Project, uuid: Uuid) -> Mat4 {
    if !project.is_bone_rig() {
        return Mat4::IDENTITY;
    }
    let chain = crate::outliner::ancestors(&project.outliner, uuid).unwrap_or_default();
    let mut m = Mat4::IDENTITY;
    let mut parent_origin = Vec3::ZERO;
    for g in chain.iter().copied().chain(std::iter::once(uuid)) {
        let Some(group) = project.group(g) else {
            continue;
        };
        let origin = v(group.origin);
        m *= Mat4::from_rotation_translation(rotation_quat(group.rotation), origin - parent_origin);
        parent_origin = origin;
    }
    m
}

/// World matrix of a cube. Vertex positions passed through it are
/// `from - origin` .. `to - origin` (see [`cube_corners`]).
pub fn cube_matrix(project: &Project, cube: &Cube) -> Mat4 {
    let origin = v(cube.origin);
    let (parent, parent_origin) = match project
        .is_bone_rig()
        .then(|| project.parent_of(cube.uuid))
        .flatten()
    {
        Some(p) => (
            group_matrix(project, p),
            project.group(p).map(|g| v(g.origin)).unwrap_or_default(),
        ),
        None => (Mat4::IDENTITY, Vec3::ZERO),
    };
    let scale = if project.rotates_cubes_like_java() && cube.rescale {
        let r = cube.rotation.map(rescale_factor);
        Vec3::new(r[1] * r[2], r[0] * r[2], r[0] * r[1])
    } else {
        Vec3::ONE
    };
    parent
        * Mat4::from_scale_rotation_translation(
            scale,
            rotation_quat(cube.rotation),
            origin - parent_origin,
        )
}

/// Parent transforms and visibility of every element, computed in one walk
/// over the outliner. Use it when transforming many elements: looking up
/// each parent separately is O(n) per element.
pub struct TransformCache {
    parents: std::collections::HashMap<Uuid, (Mat4, Vec3, bool)>,
    /// World matrix of each bone (including any animation pose).
    groups: std::collections::HashMap<Uuid, Mat4>,
    rotates_like_java: bool,
}

impl TransformCache {
    pub fn new(project: &Project) -> TransformCache {
        TransformCache::with_pose(project, None)
    }

    /// Like [`TransformCache::new`], with animation offsets applied to the
    /// bones (Blockbench adds the animated rotation and position to the
    /// bone's rest values and multiplies the scale).
    pub fn with_pose(project: &Project, pose: Option<&crate::Pose>) -> TransformCache {
        struct Walk<'a> {
            project: &'a Project,
            pose: Option<&'a crate::Pose>,
            parents: std::collections::HashMap<Uuid, (Mat4, Vec3, bool)>,
            groups: std::collections::HashMap<Uuid, Mat4>,
        }
        fn walk(w: &mut Walk, nodes: &[crate::OutlinerNode], parent: (Mat4, Vec3, bool)) {
            for node in nodes {
                w.parents.insert(node.uuid(), parent);
                if let crate::OutlinerNode::Group { uuid, children, .. } = node {
                    let Some(group) = w.project.group(*uuid) else {
                        continue;
                    };
                    let visible = parent.2 && group.visibility;
                    let child = if w.project.is_bone_rig() {
                        let origin = v(group.origin);
                        let p = w
                            .pose
                            .and_then(|p| p.get(uuid))
                            .copied()
                            .unwrap_or_default();
                        let rot = [
                            group.rotation[0] + p.rotation[0],
                            group.rotation[1] + p.rotation[1],
                            group.rotation[2] + p.rotation[2],
                        ];
                        let m = parent.0
                            * Mat4::from_scale_rotation_translation(
                                v(p.scale),
                                rotation_quat(rot),
                                origin - parent.1 + v(p.position),
                            );
                        w.groups.insert(*uuid, m);
                        (m, origin, visible)
                    } else {
                        (Mat4::IDENTITY, Vec3::ZERO, visible)
                    };
                    walk(w, children, child);
                }
            }
        }
        let mut w = Walk {
            project,
            pose,
            parents: std::collections::HashMap::with_capacity(
                project.elements.len() + project.groups.len(),
            ),
            groups: std::collections::HashMap::new(),
        };
        walk(
            &mut w,
            &project.outliner,
            (Mat4::IDENTITY, Vec3::ZERO, true),
        );
        TransformCache {
            parents: w.parents,
            groups: w.groups,
            rotates_like_java: project.rotates_cubes_like_java(),
        }
    }

    /// `false` when a parent group is hidden.
    pub fn parents_visible(&self, uuid: Uuid) -> bool {
        self.parents.get(&uuid).is_none_or(|p| p.2)
    }

    /// World matrix of a mesh: vertices are in its local space.
    pub fn mesh_matrix(&self, mesh: &crate::Mesh) -> Mat4 {
        let (parent, parent_origin, _) =
            self.parents
                .get(&mesh.uuid)
                .copied()
                .unwrap_or((Mat4::IDENTITY, Vec3::ZERO, true));
        parent
            * Mat4::from_rotation_translation(
                rotation_quat(mesh.rotation),
                v(mesh.origin) - parent_origin,
            )
    }

    /// World position of a point given in rest (model) space that belongs to
    /// `node` (e.g. a locator or null object position), following the posed
    /// parent bones.
    pub fn point(&self, node: Uuid, rest: Vec3d) -> Vec3 {
        let (parent, parent_origin, _) =
            self.parents
                .get(&node)
                .copied()
                .unwrap_or((Mat4::IDENTITY, Vec3::ZERO, true));
        parent.transform_point3(v(rest) - parent_origin)
    }

    /// World matrix of the parent bone of `node` and that bone's origin.
    pub fn parent(&self, node: Uuid) -> (Mat4, Vec3) {
        let (m, o, _) =
            self.parents
                .get(&node)
                .copied()
                .unwrap_or((Mat4::IDENTITY, Vec3::ZERO, true));
        (m, o)
    }

    /// World matrix of a group (bone), identity in non-bone formats.
    pub fn group_matrix(&self, uuid: Uuid) -> Mat4 {
        self.groups.get(&uuid).copied().unwrap_or(Mat4::IDENTITY)
    }

    /// Same as [`cube_matrix`], without walking the outliner.
    pub fn cube_matrix(&self, cube: &Cube) -> Mat4 {
        let (parent, parent_origin, _) =
            self.parents
                .get(&cube.uuid)
                .copied()
                .unwrap_or((Mat4::IDENTITY, Vec3::ZERO, true));
        let scale = if self.rotates_like_java && cube.rescale {
            let r = cube.rotation.map(rescale_factor);
            Vec3::new(r[1] * r[2], r[0] * r[2], r[0] * r[1])
        } else {
            Vec3::ONE
        };
        parent
            * Mat4::from_scale_rotation_translation(
                scale,
                rotation_quat(cube.rotation),
                v(cube.origin) - parent_origin,
            )
    }
}

/// Local-space `from`/`to` of a cube (relative to its origin), after inflate
/// and stretch. Zero-thickness axes get a tiny depth like in Blockbench.
pub fn cube_local_bounds(cube: &Cube) -> (Vec3, Vec3) {
    let (from, to) = cube.adjusted_bounds();
    let mut f = v(from) - v(cube.origin);
    let mut t = v(to) - v(cube.origin);
    for i in 0..3 {
        if f[i] == t[i] {
            t[i] += 0.001;
        }
        if f[i] > t[i] {
            std::mem::swap(&mut f[i], &mut t[i]);
        }
    }
    (f, t)
}

/// The eight corners of a cube in local space.
pub fn cube_corners(cube: &Cube) -> [Vec3; 8] {
    let (f, t) = cube_local_bounds(cube);
    [
        Vec3::new(f.x, f.y, f.z),
        Vec3::new(t.x, f.y, f.z),
        Vec3::new(f.x, t.y, f.z),
        Vec3::new(t.x, t.y, f.z),
        Vec3::new(f.x, f.y, t.z),
        Vec3::new(t.x, f.y, t.z),
        Vec3::new(f.x, t.y, t.z),
        Vec3::new(t.x, t.y, t.z),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Element, Group};

    #[test]
    fn rotation_matches_threejs_zyx() {
        // Rotating +X by 90° around Y gives -Z.
        let q = rotation_quat([0.0, 90.0, 0.0]);
        let p = q * Vec3::X;
        assert!((p - Vec3::NEG_Z).length() < 1e-5, "{p:?}");
        // ZYX: X is applied first, then Y, then Z.
        let q = rotation_quat([90.0, 90.0, 0.0]);
        let expected =
            Quat::from_rotation_y(90f32.to_radians()) * Quat::from_rotation_x(90f32.to_radians());
        assert!(q.abs_diff_eq(expected, 1e-5));
    }

    #[test]
    fn bone_parent_rotation_applies_to_child() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                origin: [0.0, 8.0, 0.0],
                rotation: [0.0, 0.0, 90.0],
                ..Default::default()
            },
            None,
        );
        let c = Cube {
            from: [0.0, 8.0, 0.0],
            to: [4.0, 9.0, 1.0],
            origin: [0.0, 8.0, 0.0],
            ..Default::default()
        };
        let id = p.add_element(Element::Cube(c), Some(g));
        let cube = p.element(id).unwrap().as_cube().unwrap();
        let m = cube_matrix(&p, cube);
        // Local +X corner (4,0,0) rotated 90° around Z lands at (0,4) above the pivot.
        let w = m.transform_point3(Vec3::new(4.0, 0.0, 0.0));
        assert!((w - Vec3::new(0.0, 12.0, 0.0)).length() < 1e-4, "{w:?}");
        assert!(
            TransformCache::new(&p)
                .cube_matrix(cube)
                .abs_diff_eq(m, 1e-6)
        );
    }

    #[test]
    fn pose_rotates_bone_children() {
        let mut p = Project::new("bedrock");
        let g = p.add_group(
            Group {
                origin: [0.0, 8.0, 0.0],
                ..Default::default()
            },
            None,
        );
        let id = p.add_element(
            Element::Cube(Cube {
                from: [0.0, 8.0, 0.0],
                to: [4.0, 9.0, 1.0],
                origin: [0.0, 8.0, 0.0],
                ..Default::default()
            }),
            Some(g),
        );
        let mut pose = crate::Pose::new();
        pose.insert(
            g,
            crate::BonePose {
                rotation: [0.0, 0.0, 90.0],
                position: [0.0, 2.0, 0.0],
                ..Default::default()
            },
        );
        let cache = TransformCache::with_pose(&p, Some(&pose));
        let cube = p.element(id).unwrap().as_cube().unwrap();
        let w = cache
            .cube_matrix(cube)
            .transform_point3(Vec3::new(4.0, 0.0, 0.0));
        // Same as the rest-pose test, rotated by the pose and lifted by 2.
        assert!((w - Vec3::new(0.0, 14.0, 0.0)).length() < 1e-4, "{w:?}");
    }

    #[test]
    fn java_block_ignores_group_transform() {
        let mut p = Project::new("java_block");
        let g = p.add_group(
            Group {
                origin: [8.0, 8.0, 8.0],
                rotation: [0.0, 45.0, 0.0],
                ..Default::default()
            },
            None,
        );
        let id = p.add_element(Element::Cube(Cube::default()), Some(g));
        let cube = p.element(id).unwrap().as_cube().unwrap();
        assert_eq!(cube_matrix(&p, cube), Mat4::IDENTITY);
    }
}
