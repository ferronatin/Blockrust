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
    (t >= 0.0).then_some(t)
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
    let mut best: Option<(Uuid, f32)> = None;
    let transforms = TransformCache::new(project);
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
