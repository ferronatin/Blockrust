//! Automatic quality review of a model: the things that make a Minecraft
//! model look amateur (flat or noisy textures, low contrast, missing face,
//! pivots away from the joints, z-fighting, floating cubes, entities that
//! sink into the ground, limbs that never move). The agent fixes what this
//! reports before showing the model.

use bb_core::{Element, FaceDirection, Project};
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct Finding {
    /// `problem` (clearly wrong), `warning` (looks off) or `tip`.
    pub level: &'static str,
    pub message: String,
}

pub struct Review {
    pub score: i64,
    pub findings: Vec<Finding>,
    pub metrics: Value,
}

impl Review {
    pub fn to_json(&self) -> Value {
        json!({
            "score": self.score,
            "verdict": match self.score {
                90.. => "great: ready to ship",
                75..=89 => "good: fix the warnings for a polished look",
                50..=74 => "needs work: fix the problems and warnings",
                _ => "rough: rework the flagged parts",
            },
            "findings": self.findings.iter().map(|f| json!({"level": f.level, "message": f.message})).collect::<Vec<_>>(),
            "metrics": self.metrics,
        })
    }
}

fn lum(p: [u8; 4]) -> f64 {
    0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
}

struct FaceStats {
    area: usize,
    mean: f64,
    std: f64,
    /// Share of horizontal neighbours that differ visibly (0..1).
    noise: f64,
    min: f64,
    max: f64,
}

fn face_stats(img: &image::RgbaImage, rect: [f64; 4]) -> Option<FaceStats> {
    let (x0, x1) = (rect[0].min(rect[2]), rect[0].max(rect[2]));
    let (y0, y1) = (rect[1].min(rect[3]), rect[1].max(rect[3]));
    let (x0, y0) = (x0.floor().max(0.0) as u32, y0.floor().max(0.0) as u32);
    let (x1, y1) = (
        (x1.ceil() as u32).min(img.width()),
        (y1.ceil() as u32).min(img.height()),
    );
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let mut vals = Vec::new();
    let mut steps = Vec::new();
    for y in y0..y1 {
        let mut prev: Option<f64> = None;
        for x in x0..x1 {
            let p = img.get_pixel(x, y).0;
            if p[3] < 16 {
                prev = None;
                continue;
            }
            let l = lum(p);
            if let Some(q) = prev {
                steps.push((l - q).abs());
            }
            prev = Some(l);
            vals.push(l);
        }
    }
    if vals.is_empty() {
        return None;
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let std = (vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
    // Busyness: the share of neighbouring pixels that visibly differ. A few eye
    // pixels or stripes keep it low; pixel-by-pixel speckle pushes it up.
    let noise = if steps.is_empty() {
        0.0
    } else {
        steps.iter().filter(|s| **s > 7.0).count() as f64 / steps.len() as f64
    };
    Some(FaceStats {
        area: vals.len(),
        mean,
        std,
        noise,
        min: vals.iter().copied().fold(f64::MAX, f64::min),
        max: vals.iter().copied().fold(f64::MIN, f64::max),
    })
}

fn group_of(project: &Project, uuid: bb_core::Uuid) -> Option<&bb_core::Group> {
    let p = project.parent_of(uuid)?;
    project.groups.iter().find(|g| g.uuid == p)
}

pub fn review(project: &Project) -> Review {
    let mut f: Vec<Finding> = Vec::new();
    let mut push = |level: &'static str, message: String| f.push(Finding { level, message });
    let entity = crate::mcextra::kind_of(project) == "entity"
        && !matches!(
            project.meta.model_format.as_str(),
            "java_block" | "bedrock_block"
        );
    let texture = project
        .textures
        .first()
        .and_then(|t| t.source.as_deref())
        .and_then(bb_texture::decode_data_url);
    let (res_w, res_h) = (project.resolution.width, project.resolution.height);

    let cubes: Vec<&bb_core::Cube> = project
        .elements
        .iter()
        .filter_map(|e| match e {
            Element::Cube(c) => Some(c),
            _ => None,
        })
        .collect();

    // ---- textures
    let mut flat = Vec::new();
    let mut noisy = Vec::new();
    let mut all_lum: Vec<f64> = Vec::new();
    if let Some(img) = &texture {
        let (sx, sy) = (
            img.width() as f64 / res_w.max(1.0),
            img.height() as f64 / res_h.max(1.0),
        );
        for c in &cubes {
            let mut cube_flat = true;
            let mut cube_noise = 0.0f64;
            let mut big = false;
            for face in &c.faces {
                if !face.enabled {
                    continue;
                }
                let r = [
                    face.uv[0] * sx,
                    face.uv[1] * sy,
                    face.uv[2] * sx,
                    face.uv[3] * sy,
                ];
                if let Some(s) = face_stats(img, r) {
                    all_lum.push(s.mean);
                    if s.area >= 24 {
                        big = true;
                        if s.std >= 4.0 {
                            cube_flat = false;
                        }
                    }
                    if s.area >= 40 {
                        cube_noise = cube_noise.max(s.noise);
                    }
                }
            }
            if big && cube_flat {
                flat.push(c.name.clone());
            }
            if std::env::var("BB_REVIEW_DEBUG").is_ok() {
                eprintln!("{} noise {cube_noise:.2}", c.name);
            }
            if cube_noise > 0.62 {
                noisy.push(c.name.clone());
            }
        }
    }
    flat.dedup();
    noisy.dedup();
    if !flat.is_empty() {
        push(
            "warning",
            format!(
                "flat-looking cubes (one colour, no texture): {}. Give them a material (hide, fur, planks, stone...), markings, a belly or art; vanilla textures always have 2-4 tones",
                flat.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
            ),
        );
    }
    if !noisy.is_empty() {
        push(
            "warning",
            format!(
                "very noisy textures on: {}. Lower \"noise\" (0.4-0.7) or use a calmer material (hide instead of dirt, skin instead of noise): busy pixels read as dirt",
                noisy.iter().take(6).cloned().collect::<Vec<_>>().join(", ")
            ),
        );
    }
    let lum_range = if all_lum.is_empty() {
        0.0
    } else {
        all_lum.iter().copied().fold(f64::MIN, f64::max)
            - all_lum.iter().copied().fold(f64::MAX, f64::min)
    };
    if texture.is_some() && cubes.len() > 2 && lum_range < 35.0 {
        push(
            if lum_range < 20.0 { "warning" } else { "tip" },
            format!(
                "low value contrast between parts (brightness range {lum_range:.0}/255): use a darker colour for limbs/trim and a lighter one for belly/snout so the shape reads from far away"
            ),
        );
    }

    // ---- face
    if entity {
        if let Some(head) = project
            .groups
            .iter()
            .find(|g| g.name.to_ascii_lowercase().contains("head"))
        {
            let mut has_face = false;
            if let Some(img) = &texture {
                let (sx, sy) = (
                    img.width() as f64 / res_w.max(1.0),
                    img.height() as f64 / res_h.max(1.0),
                );
                // Eyes can be on the front or, for fish and birds, on the sides.
                for c in cubes
                    .iter()
                    .filter(|c| project.parent_of(c.uuid) == Some(head.uuid))
                {
                    for dir in [
                        FaceDirection::North,
                        FaceDirection::East,
                        FaceDirection::West,
                    ] {
                        let face = &c.faces[dir.index()];
                        if !face.enabled {
                            continue;
                        }
                        let r = [
                            face.uv[0] * sx,
                            face.uv[1] * sy,
                            face.uv[2] * sx,
                            face.uv[3] * sy,
                        ];
                        if let Some(s) = face_stats(img, r)
                            && (s.mean - s.min > 50.0 || s.max - s.mean > 35.0 || s.std > 22.0)
                        {
                            has_face = true;
                        }
                    }
                }
            }
            if !has_face {
                push(
                    "problem",
                    format!(
                        "\"{}\" has no visible face on its front (north, -Z): add eyes with \"face\" (template) or face art; a mob without eyes looks unfinished",
                        head.name
                    ),
                );
            }
        } else if cubes.len() > 3 {
            push("tip", "no part named \"head\": name the head part \"head\" so look/idle presets and this review can find it".into());
        }
    }

    // ---- pivots
    let mut bad_pivot = Vec::new();
    let mut low_joint = Vec::new();
    for g in &project.groups {
        let n = g.name.to_ascii_lowercase();
        let limb = ["leg", "arm", "wing", "tail", "ear", "fin"]
            .iter()
            .any(|k| n.contains(k));
        if !limb {
            continue;
        }
        let own: Vec<&&bb_core::Cube> = cubes
            .iter()
            .filter(|c| project.parent_of(c.uuid) == Some(g.uuid))
            .collect();
        if own.is_empty()
            || own
                .iter()
                .any(|c| c.rotation.iter().any(|r| r.abs() > 1e-6))
        {
            continue;
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for c in &own {
            for i in 0..3 {
                lo[i] = lo[i].min(c.from[i].min(c.to[i]));
                hi[i] = hi[i].max(c.from[i].max(c.to[i]));
            }
        }
        let p = g.origin;
        if (0..3).any(|i| p[i] < lo[i] - 1.5 || p[i] > hi[i] + 1.5) {
            bad_pivot.push(g.name.clone());
        } else if (n.contains("leg") || n.contains("arm"))
            && hi[1] - lo[1] >= 3.0
            && p[1] < hi[1] - 0.35 * (hi[1] - lo[1])
        {
            low_joint.push(g.name.clone());
        }
    }
    if !bad_pivot.is_empty() {
        push(
            "problem",
            format!(
                "pivots far from their cubes: {} — the part will swing around empty space. Put the pivot at the joint (where it attaches)",
                bad_pivot.join(", ")
            ),
        );
    }
    if !low_joint.is_empty() {
        push(
            "warning",
            format!(
                "limb pivots not at the top joint: {} — legs and arms rotate from the hip/shoulder, so put the pivot at the top of the limb",
                low_joint.join(", ")
            ),
        );
    }

    // ---- z-fighting (coplanar overlapping faces of unrotated cubes)
    let mut fights = Vec::new();
    let plain: Vec<&&bb_core::Cube> = cubes
        .iter()
        .filter(|c| c.rotation.iter().all(|r| r.abs() < 1e-6) && c.inflate.abs() < 1e-6)
        .filter(|c| {
            group_of(project, c.uuid).is_none_or(|g| g.rotation.iter().all(|r| r.abs() < 1e-6))
        })
        .collect();
    'outer: for (i, a) in plain.iter().enumerate() {
        for b in plain.iter().skip(i + 1) {
            for axis in 0..3 {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let ov = |k: usize| (a.to[k].min(b.to[k]) - a.from[k].max(b.from[k])) > 0.01;
                if !(ov(u) && ov(v)) {
                    continue;
                }
                for (pa, pb) in [(a.from[axis], b.from[axis]), (a.to[axis], b.to[axis])] {
                    if (pa - pb).abs() < 1e-4 {
                        fights.push(format!("{} / {}", a.name, b.name));
                        if fights.len() >= 6 {
                            break 'outer;
                        }
                    }
                }
            }
        }
    }
    fights.dedup();
    if !fights.is_empty() {
        push(
            "warning",
            format!(
                "z-fighting (two faces in the same plane flicker): {}. Make one box 1 px bigger/smaller or use \"inflate\": 0.01-0.25 on the outer one",
                fights.join(", ")
            ),
        );
    }

    // ---- floating cubes
    let mut floating = Vec::new();
    if cubes.len() > 1 {
        for (i, a) in cubes.iter().enumerate() {
            if a.rotation.iter().any(|r| r.abs() > 1e-6) {
                continue;
            }
            let touches = cubes.iter().enumerate().any(|(j, b)| {
                j != i
                    && (0..3).all(|k| {
                        a.from[k].min(a.to[k]) <= b.from[k].max(b.to[k]) + 0.6
                            && b.from[k].min(b.to[k]) <= a.from[k].max(a.to[k]) + 0.6
                    })
            });
            if !touches {
                floating.push(a.name.clone());
            }
        }
    }
    if !floating.is_empty() && floating.len() < cubes.len() {
        push(
            "warning",
            format!(
                "floating cubes (not touching anything): {}. Attach them or check their coordinates",
                floating
                    .iter()
                    .take(6)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }

    // ---- ground and size
    let mut min_y = f64::MAX;
    let mut max_y = f64::MIN;
    for c in &cubes {
        min_y = min_y.min(c.from[1].min(c.to[1]));
        max_y = max_y.max(c.from[1].max(c.to[1]));
    }
    if entity && !cubes.is_empty() {
        if min_y < -0.05 {
            push(
                "problem",
                format!(
                    "the entity goes below the ground (lowest point y = {min_y:.1}); feet stand on y = 0"
                ),
            );
        } else if min_y > 0.5
            && project
                .groups
                .iter()
                .any(|g| g.name.to_ascii_lowercase().contains("leg"))
            && project
                .groups
                .iter()
                .all(|g| g.rotation.iter().all(|r| r.abs() < 1e-6))
        {
            push(
                "warning",
                format!(
                    "the entity floats above the ground (lowest point y = {min_y:.1}); feet stand on y = 0"
                ),
            );
        }
        if max_y - min_y > 64.0 {
            push(
                "tip",
                format!(
                    "very tall ({:.0} px = {:.1} blocks); vanilla mobs are 8-48 px tall",
                    max_y - min_y,
                    (max_y - min_y) / 16.0
                ),
            );
        }
    }

    // ---- animation
    if entity {
        if project.animations.is_empty() && project.groups.len() > 1 {
            push(
                "tip",
                "no animations: add at least idle and walk (presets) so the mob feels alive".into(),
            );
        } else {
            let animated: Vec<String> = project
                .animations
                .iter()
                .flat_map(|a| a.animators.iter().map(|(_, x)| x.name.to_ascii_lowercase()))
                .collect();
            let still: Vec<String> = project
                .groups
                .iter()
                .filter(|g| {
                    let n = g.name.to_ascii_lowercase();
                    (n.contains("leg") || n.contains("wing") || n.contains("tail"))
                        && !animated.contains(&n)
                })
                .map(|g| g.name.clone())
                .collect();
            if !still.is_empty() && !project.animations.is_empty() {
                push(
                    "tip",
                    format!(
                        "parts that never move in any animation: {} — add them to walk/idle (legs, wings, tail)",
                        still.join(", ")
                    ),
                );
            }
            if !project.animations.iter().any(|a| a.name.contains("idle")) {
                push("tip", "no idle animation: a subtle idle (breathing, head turn, tail sway) makes the mob feel alive in game".into());
            }
        }
    }

    let score = 100
        - f.iter()
            .map(|x| match x.level {
                "problem" => 25,
                "warning" => 10,
                _ => 3,
            })
            .sum::<i64>();
    Review {
        score: score.max(0),
        findings: f,
        metrics: json!({
            "cubes": cubes.len(),
            "parts": project.groups.len(),
            "height_px": if cubes.is_empty() { 0.0 } else { max_y - min_y },
            "brightness_range": lum_range.round(),
            "animations": project.animations.len(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_mobs_review_well() {
        for (t, b) in [
            ("quadruped", "pig"),
            ("biped", "humanoid"),
            ("bird", "chicken"),
        ] {
            let spec = json!({"name": b, "template": t, "build": b});
            let (p, _, _) = crate::minecraft::build(&spec).unwrap();
            let r = review(&p);
            assert!(r.score >= 75, "{t}/{b}: {:?}", r.findings);
        }
    }

    #[test]
    fn faceless_mob_is_flagged() {
        let spec = json!({"style": "minecraft", "kind": "entity", "palette": {"a": "#808080"},
            "parts": [{"name": "body", "pivot": [0, 4, 0], "shapes": [{"type": "box", "from": [-4, 0, -4], "to": [4, 8, 4], "color": "a"}]},
                      {"name": "head", "parent": "body", "pivot": [0, 8, 0], "shapes": [{"type": "box", "from": [-3, 8, -3], "to": [3, 14, 3], "color": "a", "shading": "none"}]}]});
        let (p, _, _) = crate::minecraft::build(&spec).unwrap();
        let r = review(&p);
        assert!(
            r.findings
                .iter()
                .any(|f| f.message.contains("no visible face")),
            "{:?}",
            r.findings
        );
    }
}
