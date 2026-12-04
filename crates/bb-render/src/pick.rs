//! Ray picking against cubes (oriented boxes), done on the CPU.

use bb_core::transform::{TransformCache, cube_local_bounds};
use bb_core::{Project, Uuid};
use glam::Vec3;

/// Ray/box slab test in the box's local space. Returns the entry distance.
fn ray_box(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let inv = dir.recip();
    let t1 = (min - origin) * inv;
    let t2 = (max - origin) * inv;
    let tmin = t1.min(t2).max_element();
    let tmax = t1.max(t2).min_element();
    (tmax >= tmin.max(0.0)).then_some(tmin.max(0.0))
}

/// Möller–Trumbore ray/triangle test (double sided).
pub fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    ray_triangle_bary(origin, dir, a, b, c).map(|(t, _, _)| t)
}

/// Like [`ray_triangle`], also returning the barycentric `u`, `v` of the hit
/// (weights of `b` and `c`).
pub fn ray_triangle_bary(
    origin: Vec3,
    dir: Vec3,
    a: Vec3,
    b: Vec3,
    c: Vec3,
) -> Option<(f32, f32, f32)> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t >= 0.0).then_some((t, u, v))
}

/// Where a paint stroke lands: the element, the texture of the face that was
/// hit and the UV (texture pixels in project UV space) under the ray.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintHit {
    pub element: Uuid,
    pub texture: Option<Uuid>,
    pub uv: [f64; 2],
    pub distance: f32,
}

fn face_texture(t: &bb_core::FaceTexture) -> Option<Uuid> {
    match t {
        bb_core::FaceTexture::Texture(u) => Some(*u),
        _ => None,
    }
}

/// Finds the textured point under the ray, for painting on the model.
pub fn pick_paint(project: &Project, origin: Vec3, dir: Vec3) -> Option<PaintHit> {
    use bb_core::element::FaceDirection;
    let transforms = TransformCache::new(project);
    let mut best: Option<PaintHit> = None;
    let mut consider = |hit: PaintHit| {
        if best.as_ref().is_none_or(|b| hit.distance < b.distance) {
            best = Some(hit);
        }
    };
    for element in &project.elements {
        match element {
            bb_core::Element::Cube(cube)
                if cube.visibility && transforms.parents_visible(cube.uuid) =>
            {
                let m = transforms.cube_matrix(cube);
                let inv = m.inverse();
                let (lo, ld) = (inv.transform_point3(origin), inv.transform_vector3(dir));
                let (min, max) = cube_local_bounds(cube);
                let Some(t_local) = ray_box(lo, ld, min, max) else {
                    continue;
                };
                let p = lo + ld * t_local;
                // The face whose plane the hit point lies on.
                let candidates = [
                    (FaceDirection::East, (p.x - max.x).abs()),
                    (FaceDirection::West, (p.x - min.x).abs()),
                    (FaceDirection::Up, (p.y - max.y).abs()),
                    (FaceDirection::Down, (p.y - min.y).abs()),
                    (FaceDirection::South, (p.z - max.z).abs()),
                    (FaceDirection::North, (p.z - min.z).abs()),
                ];
                let (face_dir, _) = candidates
                    .into_iter()
                    .filter(|(d, _)| cube.face(*d).texture != bb_core::FaceTexture::Disabled)
                    .min_by(|a, b| a.1.total_cmp(&b.1))?;
                let corners = crate::mesh::face_corners(face_dir, min, max);
                let uvs = crate::mesh::face_uv_corners(cube, face_dir);
                let (c0, c1, c2) = (corners[0], corners[1], corners[2]);
                let s = ((p - c0).dot(c1 - c0) / (c1 - c0).length_squared().max(1e-9)) as f64;
                let t = ((p - c0).dot(c2 - c0) / (c2 - c0).length_squared().max(1e-9)) as f64;
                let uv = [
                    uvs[0][0] + s * (uvs[1][0] - uvs[0][0]) + t * (uvs[2][0] - uvs[0][0]),
                    uvs[0][1] + s * (uvs[1][1] - uvs[0][1]) + t * (uvs[2][1] - uvs[0][1]),
                ];
                let distance = (m.transform_point3(p) - origin).length();
                consider(PaintHit {
                    element: cube.uuid,
                    texture: face_texture(&cube.face(face_dir).texture),
                    uv,
                    distance,
                });
            }
            bb_core::Element::Mesh(mesh)
                if mesh.visibility && transforms.parents_visible(mesh.uuid) =>
            {
                let m = transforms.mesh_matrix(mesh);
                let world = |k: &str| {
                    let p = mesh.vertex(k).unwrap_or_default();
                    m.transform_point3(Vec3::new(p.x as f32, p.y as f32, p.z as f32))
                };
                for (_, face) in &mesh.faces {
                    for tri in mesh.triangles(face) {
                        if let Some((t, u, v)) = ray_triangle_bary(
                            origin,
                            dir,
                            world(tri[0]),
                            world(tri[1]),
                            world(tri[2]),
                        ) {
                            let (a, b, c) =
                                (face.uv_of(tri[0]), face.uv_of(tri[1]), face.uv_of(tri[2]));
                            let w = (1.0 - u - v) as f64;
                            let (u, v) = (u as f64, v as f64);
                            consider(PaintHit {
                                element: mesh.uuid,
                                texture: face_texture(&face.texture),
                                uv: [
                                    w * a[0] + u * b[0] + v * c[0],
                                    w * a[1] + u * b[1] + v * c[1],
                                ],
                                distance: t,
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    best
}

/// The face of a mesh hit by the ray: `(face key, distance)`.
pub fn pick_mesh_face(
    project: &Project,
    mesh: &bb_core::Mesh,
    origin: Vec3,
    dir: Vec3,
) -> Option<(String, f32)> {
    let m = TransformCache::new(project).mesh_matrix(mesh);
    let world = |k: &str| {
        let p = mesh.vertex(k).unwrap_or_default();
        m.transform_point3(Vec3::new(p.x as f32, p.y as f32, p.z as f32))
    };
    let mut best: Option<(String, f32)> = None;
    for (key, face) in &mesh.faces {
        for tri in mesh.triangles(face) {
            if let Some(t) = ray_triangle(origin, dir, world(tri[0]), world(tri[1]), world(tri[2]))
                && best.as_ref().is_none_or(|(_, b)| t < *b)
            {
                best = Some((key.clone(), t));
            }
        }
    }
    best
}

/// The nearest visible element (cube or mesh) hit by the ray, with bones
/// posed by `pose` (animation mode).
pub fn pick_element_posed(
    project: &Project,
    pose: Option<&bb_core::Pose>,
    origin: Vec3,
    dir: Vec3,
) -> Option<(Uuid, f32)> {
    let transforms = TransformCache::with_pose(project, pose);
    let mut best = pick_cube_with(project, &transforms, origin, dir);
    for element in &project.elements {
        let Some(mesh) = element.as_mesh() else {
            continue;
        };
        if !mesh.visibility || !transforms.parents_visible(mesh.uuid) {
            continue;
        }
        let m = transforms.mesh_matrix(mesh);
        let world = |k: &str| {
            let p = mesh.vertex(k).unwrap_or_default();
            m.transform_point3(Vec3::new(p.x as f32, p.y as f32, p.z as f32))
        };
        for (_, face) in &mesh.faces {
            for tri in mesh.triangles(face) {
                if let Some(t) =
                    ray_triangle(origin, dir, world(tri[0]), world(tri[1]), world(tri[2]))
                    && best.is_none_or(|(_, b)| t < b)
                {
                    best = Some((mesh.uuid, t));
                }
            }
        }
    }
    best
}

/// The nearest visible element (cube or mesh) hit by the ray.
pub fn pick_element(project: &Project, origin: Vec3, dir: Vec3) -> Option<(Uuid, f32)> {
    let mut best = pick_cube(project, origin, dir);
    for element in &project.elements {
        let Some(mesh) = element.as_mesh() else {
            continue;
        };
        if !mesh.visibility {
            continue;
        }
        if let Some((_, t)) = pick_mesh_face(project, mesh, origin, dir)
            && best.is_none_or(|(_, b)| t < b)
        {
            best = Some((mesh.uuid, t));
        }
    }
    best
}

/// The nearest visible cube hit by the ray, with the hit distance.
pub fn pick_cube(project: &Project, origin: Vec3, dir: Vec3) -> Option<(Uuid, f32)> {
    pick_cube_with(project, &TransformCache::new(project), origin, dir)
}

fn pick_cube_with(
    project: &Project,
    transforms: &TransformCache,
    origin: Vec3,
    dir: Vec3,
) -> Option<(Uuid, f32)> {
    let mut best: Option<(Uuid, f32)> = None;
    for element in &project.elements {
        let Some(cube) = element.as_cube() else {
            continue;
        };
        if !cube.visibility || !transforms.parents_visible(cube.uuid) {
            continue;
        }
        let m = transforms.cube_matrix(cube);
        let inv = m.inverse();
        let lo = inv.transform_point3(origin);
        let ld = inv.transform_vector3(dir);
        let (min, max) = cube_local_bounds(cube);
        if let Some(t_local) = ray_box(lo, ld, min, max) {
            // Convert the distance back to world units.
            let hit = m.transform_point3(lo + ld * t_local);
            let t = (hit - origin).length();
            if best.is_none_or(|(_, b)| t < b) {
                best = Some((cube.uuid, t));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::{Cube, Element};

    #[test]
    fn picks_nearest_cube() {
        let mut p = Project::new("free");
        let far = p.add_element(
            Element::Cube(Cube {
                from: [0.0, 0.0, -20.0],
                to: [4.0, 4.0, -16.0],
                ..Default::default()
            }),
            None,
        );
        let near = p.add_element(
            Element::Cube(Cube {
                from: [0.0, 0.0, 0.0],
                to: [4.0, 4.0, 4.0],
                ..Default::default()
            }),
            None,
        );
        let hit = pick_cube(&p, Vec3::new(2.0, 2.0, 50.0), Vec3::NEG_Z).unwrap();
        assert_eq!(hit.0, near);
        assert!((hit.1 - 46.0).abs() < 1e-3);
        let miss = pick_cube(&p, Vec3::new(10.0, 2.0, 50.0), Vec3::NEG_Z);
        assert!(miss.is_none());
        let _ = far;
    }

    #[test]
    fn picks_mesh_faces() {
        let mut p = Project::new("free");
        let mesh = bb_core::Mesh::cube(4.0, 16.0);
        let top_key = mesh.faces[2].0.clone();
        let id = p.add_element(Element::Mesh(mesh), None);
        let (hit, t) = pick_element(&p, Vec3::new(0.5, 50.0, 0.5), Vec3::NEG_Y).unwrap();
        assert_eq!(hit, id);
        assert!((t - 46.0).abs() < 1e-3);
        let mesh = p.element(id).unwrap().as_mesh().unwrap();
        let (face, _) = pick_mesh_face(&p, mesh, Vec3::new(0.5, 50.0, 0.5), Vec3::NEG_Y).unwrap();
        assert_eq!(face, top_key);
    }

    #[test]
    fn paint_hit_gives_face_uv() {
        let mut p = Project::new("java_block");
        let tex = bb_core::Texture::default();
        let tid = tex.uuid;
        p.textures.push(tex);
        let mut c = Cube {
            from: [0.0, 0.0, 0.0],
            to: [16.0, 16.0, 16.0],
            ..Default::default()
        };
        let up = c.face_mut(bb_core::element::FaceDirection::Up);
        up.texture = bb_core::FaceTexture::Texture(tid);
        up.uv = [0.0, 0.0, 16.0, 16.0];
        p.add_element(Element::Cube(c), None);
        // Straight down onto the top face at x=4, z=12.
        let hit = pick_paint(&p, Vec3::new(4.0, 40.0, 12.0), Vec3::NEG_Y).unwrap();
        assert_eq!(hit.texture, Some(tid));
        assert!(
            (hit.uv[0] - 4.0).abs() < 1e-4 && (hit.uv[1] - 12.0).abs() < 1e-4,
            "{:?}",
            hit.uv
        );
    }

    #[test]
    fn picks_rotated_cube() {
        let mut p = Project::new("free");
        let id = p.add_element(
            Element::Cube(Cube {
                from: [-8.0, -0.5, -0.5],
                to: [8.0, 0.5, 0.5],
                rotation: [0.0, 90.0, 0.0],
                ..Default::default()
            }),
            None,
        );
        // Rotated 90° around Y the bar lies along Z, so a ray along X at z=6 hits it.
        assert_eq!(
            pick_cube(&p, Vec3::new(-20.0, 0.0, 6.0), Vec3::X).map(|h| h.0),
            Some(id)
        );
        // ...and a ray along Z at x=6 misses it.
        assert!(pick_cube(&p, Vec3::new(6.0, 0.0, -20.0), Vec3::Z).is_none());
        assert!(pick_cube(&p, Vec3::new(-20.0, 3.0, 6.0), Vec3::X).is_none());
    }
}
