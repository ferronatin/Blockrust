//! Inverse kinematics with null objects, ported from Blockbench's
//! `NullObjectAnimator.displayIK` and `js/animations/fabrik.ts`.
//!
//! A null object with an `ik_target` drags the chain of bones from its
//! `ik_source` (or its parent) down to the target towards its animated
//! position. The result is written into the pose as extra bone rotation.

use bb_core::animation::{Animation, Keyframe, Pose};
use bb_core::transform::{TransformCache, rotation_quat};
use bb_core::{Element, OtherElement, Project, Uuid};
use glam::{EulerRot, Quat, Vec3};

use crate::sample::Sampler;

/// FABRIK: moves `bones` (joint positions, root first) so that the last
/// one reaches `target`, optionally bending towards `pole`.
pub fn fabrik(bones: &mut [Vec3], target: Vec3, pole: Option<Vec3>) {
    let n = bones.len();
    if n < 2 {
        return;
    }
    let base = bones[0];
    let distances: Vec<f32> = (0..n - 1)
        .map(|i| bones[i].distance(bones[i + 1]))
        .collect();
    let total: f32 = distances.iter().sum();
    let dist = bones[0].distance(target);
    if dist > total {
        // Unreachable: stretch straight towards the target.
        for i in 0..n - 1 {
            let r = bones[i].distance(target).max(1e-6);
            let lambda = distances[i] / r;
            bones[i + 1] = bones[i] * (1.0 - lambda) + target * lambda;
        }
    } else {
        if let Some(pole) = pole
            && n > 2
        {
            pre_bend(bones, target, pole, &distances, total);
        }
        let mut diff = target.distance(bones[n - 1]);
        let mut iterations = 100;
        while diff > 0.001 && iterations > 0 {
            bones[n - 1] = target;
            for i in (0..n - 1).rev() {
                let (p, p2) = (bones[i], bones[i + 1]);
                let lambda = distances[i] / p.distance(p2).max(0.0001);
                bones[i] = p2 * (1.0 - lambda) + p * lambda;
            }
            bones[0] = base;
            for i in 0..n - 1 {
                let (p, p2) = (bones[i], bones[i + 1]);
                let lambda = distances[i] / p.distance(p2).max(0.0001);
                bones[i + 1] = p * (1.0 - lambda) + p2 * lambda;
            }
            diff = target.distance(bones[n - 1]);
            iterations -= 1;
        }
    }
    // Pole alignment: rotate the inner joints around the root-tip axis.
    if let Some(pole) = pole
        && n > 2
        && dist < total
    {
        let root = bones[0];
        let line = (bones[n - 1] - root).normalize_or_zero();
        if line.length_squared() < 1e-6 {
            return;
        }
        let mid = bones[(n - 1) / 2];
        let current = (mid - (root + line * (mid - root).dot(line))).normalize_or_zero();
        let wanted = (pole - (root + line * (pole - root).dot(line))).normalize_or_zero();
        if current.length_squared() > 1e-4 && wanted.length_squared() > 1e-4 {
            // Rotate about the root-tip line itself (a plain arc between
            // opposite directions would pick an arbitrary axis).
            let angle = current.cross(wanted).dot(line).atan2(current.dot(wanted));
            let q = Quat::from_axis_angle(line, angle);
            for b in bones.iter_mut().take(n - 1).skip(1) {
                *b = root + q * (*b - root);
            }
        }
    }
}

fn pre_bend(bones: &mut [Vec3], target: Vec3, pole: Vec3, distances: &[f32], total: f32) {
    let n = bones.len();
    let root = bones[0];
    let line = (target - root).normalize_or_zero();
    if line.length_squared() < 0.5 {
        return;
    }
    let max_offset = (1..n - 1)
        .map(|i| {
            let o = bones[i] - root;
            (o - line * o.dot(line)).length()
        })
        .fold(0.0, f32::max);
    if max_offset > total * 0.05 {
        return;
    }
    let mut bend = pole - root;
    bend -= line * bend.dot(line);
    if bend.length_squared() < 1e-8 {
        return;
    }
    let bend = bend.normalize();
    for i in 1..n - 1 {
        bones[i] += bend * distances[i - 1].min(distances[i]) * 0.25;
    }
}

/// A node of an IK chain: a bone, or a locator / null object at the tip.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Node {
    Group(Uuid),
    Point(Uuid),
}

fn node_position(project: &Project, cache: &TransformCache, node: Node) -> Option<Vec3> {
    match node {
        Node::Group(g) => Some(cache.group_matrix(g).transform_point3(Vec3::ZERO)),
        Node::Point(e) => match project.element(e)? {
            Element::Other(o) => Some(cache.point(e, o.position())),
            _ => None,
        },
    }
}

fn resolve(project: &Project, uuid: &str) -> Option<Node> {
    let id: Uuid = uuid.parse().ok()?;
    if project.group(id).is_some() {
        Some(Node::Group(id))
    } else if matches!(project.element(id), Some(Element::Other(_))) {
        Some(Node::Point(id))
    } else {
        None
    }
}

/// `getIKChain`: bones from the chain root down to the target.
fn chain(project: &Project, null: &OtherElement) -> Option<Vec<Node>> {
    let target = resolve(project, null.str_field("ik_target"))?;
    let target_id = match target {
        Node::Group(u) | Node::Point(u) => u,
    };
    let explicit: Option<Uuid> = null.str_field("ik_source").parse().ok();
    let source = explicit.or_else(|| project.parent_of(null.uuid));
    let mut nodes = vec![target];
    let mut current = project.parent_of(target_id);
    loop {
        match current {
            Some(c) if Some(c) == source => break,
            Some(c) => {
                nodes.push(Node::Group(c));
                current = project.parent_of(c);
            }
            // Reached the root: valid only when the source is the root.
            None if source.is_none() => break,
            None => return None,
        }
    }
    if let Some(s) = explicit {
        nodes.push(Node::Group(s));
    }
    nodes.reverse();
    Some(nodes)
}

/// Degrees in Blockbench's ZYX order.
fn euler_deg(q: Quat) -> [f64; 3] {
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    [x, y, z].map(|a| f64::from(a.to_degrees()))
}

/// Bones whose rotation is driven by IK in this animation.
pub fn driven_bones(project: &Project, animation: &Animation) -> Vec<Uuid> {
    let mut out = Vec::new();
    for e in &project.elements {
        let Element::Other(null) = e else { continue };
        if null.kind != "null_object" || null.str_field("ik_target").is_empty() {
            continue;
        }
        if animation
            .animator(null.uuid)
            .is_none_or(|a| a.channel("position").next().is_none())
        {
            continue;
        }
        for n in chain(project, null).unwrap_or_default() {
            if let Node::Group(g) = n
                && !out.contains(&g)
            {
                out.push(g);
            }
        }
    }
    out
}

/// Applies every IK null object of the animation to `pose`.
pub fn apply(
    project: &Project,
    animation: &Animation,
    time: f64,
    sampler: &mut Sampler,
    pose: &mut Pose,
) {
    let nulls: Vec<&OtherElement> = project
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Other(o)
                if o.kind == "null_object" && !o.str_field("ik_target").is_empty() =>
            {
                Some(o)
            }
            _ => None,
        })
        .collect();
    for null in nulls {
        // IK is off while the null object has no position keyframes.
        let Some(animator) = animation.animator(null.uuid) else {
            continue;
        };
        let kfs: Vec<&Keyframe> = animator.channel("position").collect();
        let Some(offset) = sampler.channel(&kfs, time) else {
            continue;
        };
        let Some(nodes) = chain(project, null) else {
            continue;
        };
        solve(project, null, &nodes, offset, pose);
    }
}

fn solve(
    project: &Project,
    null: &OtherElement,
    nodes: &[Node],
    offset: [f64; 3],
    pose: &mut Pose,
) {
    let mut cache = TransformCache::with_pose(project, Some(pose));
    let rest = null.position();
    let target = cache.point(
        null.uuid,
        [
            rest[0] + offset[0],
            rest[1] + offset[1],
            rest[2] + offset[2],
        ],
    );
    let pole = resolve(project, null.str_field("ik_pole"))
        .and_then(|n| node_position(project, &cache, n))
        .map(|p| p + Vec3::new(0.0017, 0.0, 0.0017));
    let target_node = *nodes.last().expect("chain has the target");
    let lock_rotation = null.bool_field("lock_ik_target_rotation");
    let original_target_rot = match target_node {
        Node::Group(g) if lock_rotation => {
            Some(cache.group_matrix(g).to_scale_rotation_translation().1)
        }
        _ => None,
    };

    // Skip nodes sharing their pivot with the next one (zero-length segments).
    let mut chain: Vec<Node> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let keep = i == nodes.len() - 1
            || match (
                node_position(project, &cache, *n),
                node_position(project, &cache, nodes[i + 1]),
            ) {
                (Some(a), Some(b)) => a.distance(b) > 1e-4,
                _ => false,
            };
        if keep {
            chain.push(*n);
        }
    }
    if chain.len() < 2 {
        return;
    }
    let mut points: Vec<Vec3> = chain
        .iter()
        .filter_map(|n| node_position(project, &cache, *n))
        .collect();
    if points.len() != chain.len() {
        return;
    }
    let before = points.clone();
    fabrik(&mut points, target, pole);

    // Rotate each bone so the direction to the next joint matches the solution.
    for i in 0..chain.len() - 1 {
        let Node::Group(bone) = chain[i] else {
            continue;
        };
        let Some(group) = project.group(bone) else {
            continue;
        };
        let (parent, _) = cache.parent(bone);
        let inv = parent.inverse();
        let pivot = node_position(project, &cache, chain[i]).unwrap_or(before[i]);
        let current_next = node_position(project, &cache, chain[i + 1]).unwrap_or(before[i + 1]);
        let from =
            (inv.transform_point3(current_next) - inv.transform_point3(pivot)).normalize_or_zero();
        let to =
            (inv.transform_point3(points[i + 1]) - inv.transform_point3(pivot)).normalize_or_zero();
        if from.length_squared() < 0.5 || to.length_squared() < 0.5 {
            continue;
        }
        let q = Quat::from_rotation_arc(from, to);
        let entry = pose.entry(bone).or_default();
        let local = rotation_quat([
            group.rotation[0] + entry.rotation[0],
            group.rotation[1] + entry.rotation[1],
            group.rotation[2] + entry.rotation[2],
        ]);
        let solved = euler_deg(q * local);
        entry.rotation = [0, 1, 2].map(|k| solved[k] - group.rotation[k]);
        cache = TransformCache::with_pose(project, Some(pose));
    }

    if let (Some(world_rot), Node::Group(g)) = (original_target_rot, target_node)
        && let Some(group) = project.group(g)
    {
        let (parent, _) = cache.parent(g);
        let parent_rot = parent.to_scale_rotation_translation().1;
        let local = euler_deg(parent_rot.inverse() * world_rot);
        let entry = pose.entry(g).or_default();
        entry.rotation = [0, 1, 2].map(|k| local[k] - group.rotation[k]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::Group;

    #[test]
    fn fabrik_reaches_reachable_target() {
        let mut pts = vec![
            Vec3::ZERO,
            Vec3::new(0.0, 5.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
        ];
        let target = Vec3::new(4.0, 6.0, 0.0);
        fabrik(&mut pts, target, Some(Vec3::new(10.0, 5.0, 0.0)));
        assert!(pts[2].distance(target) < 0.01, "{pts:?}");
        assert!((pts[0].distance(pts[1]) - 5.0).abs() < 0.01);
        assert!((pts[1].distance(pts[2]) - 5.0).abs() < 0.01);
    }

    #[test]
    fn null_object_bends_a_leg() {
        let mut p = Project::new("bedrock");
        let hip = p.add_group(
            Group {
                name: "hip".into(),
                origin: [0.0, 12.0, 0.0],
                ..Default::default()
            },
            None,
        );
        let knee = p.add_group(
            Group {
                name: "knee".into(),
                origin: [0.0, 6.0, 0.0],
                ..Default::default()
            },
            Some(hip),
        );
        let foot = p.add_group(
            Group {
                name: "foot".into(),
                origin: [0.0, 0.0, 0.0],
                ..Default::default()
            },
            Some(knee),
        );
        let mut null = OtherElement::null_object("foot_ik", [0.0, 0.0, 0.0]);
        null.set_str_field("ik_target", &foot.to_string());
        null.set_str_field("ik_source", &hip.to_string());
        let null_id = null.uuid;
        p.add_element(Element::Other(null), None);

        let mut a = Animation::default();
        let an = a.animator_mut(null_id, "foot_ik");
        an.kind = "null_object".into();
        an.keyframes
            .push(Keyframe::new("position", 0.0, [0.0, 4.0, 4.0]));

        let mut sampler = Sampler::default();
        let mut pose = sampler.pose(&p, &a, 0.0);
        apply(&p, &a, 0.0, &mut sampler, &mut pose);
        assert!(pose.contains_key(&hip) && pose.contains_key(&knee));
        let cache = TransformCache::with_pose(&p, Some(&pose));
        let foot_pos = cache.group_matrix(foot).transform_point3(Vec3::ZERO);
        assert!(
            foot_pos.distance(Vec3::new(0.0, 4.0, 4.0)) < 0.05,
            "foot at {foot_pos:?}"
        );
    }
}
