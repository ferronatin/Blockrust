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

/// The nearest visible, unlocked cube hit by the ray, with the hit distance.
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
