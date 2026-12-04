//! Wavefront OBJ export (`.obj` + `.mtl` + texture PNGs), for using models
//! in Blender, game engines and 3D printing slicers.

use std::fmt::Write as _;
use std::path::Path;

use base64::Engine;
use bb_core::transform::TransformCache;
use bb_core::{Element, FaceDirection, FaceTexture, Project};
use glam::Vec3;

fn texture_png(project: &Project, uuid: bb_core::Uuid) -> Option<Vec<u8>> {
    let t = project.texture(uuid)?;
    let data = t.source.as_deref()?.split_once(";base64,")?.1;
    base64::engine::general_purpose::STANDARD.decode(data).ok()
}

/// Writes `path` (.obj) plus a `.mtl` and one PNG per used texture beside it.
/// `pose` bakes an animation frame into the geometry.
pub fn export(
    project: &Project,
    path: &Path,
    pose: Option<&bb_core::Pose>,
) -> Result<Vec<String>, String> {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "model".into());
    let dir = path.parent().unwrap_or(Path::new("."));
    let cache = TransformCache::with_pose(project, pose);
    let mut obj = String::new();
    let mut mtl = String::new();
    let mut written = vec![path.display().to_string()];
    let _ = writeln!(obj, "# Exported by Blockrust\nmtllib {stem}.mtl");
    let mut used: Vec<bb_core::Uuid> = Vec::new();
    let (mut nv, mut nt) = (0usize, 0usize);
    let mut current_mtl: Option<String> = None;
    let mut set_mtl = |obj: &mut String, tex: &FaceTexture, used: &mut Vec<bb_core::Uuid>| {
        let name = match tex {
            FaceTexture::Texture(u) => {
                if !used.contains(u) {
                    used.push(*u);
                }
                format!("m_{}", used.iter().position(|x| x == u).unwrap_or(0))
            }
            _ => "none".into(),
        };
        if current_mtl.as_deref() != Some(&name) {
            let _ = writeln!(obj, "usemtl {name}");
            current_mtl = Some(name);
        }
    };
    for e in &project.elements {
        if !cache.parents_visible(e.uuid()) || !e.visible() {
            continue;
        }
        match e {
            Element::Cube(cube) => {
                let _ = writeln!(obj, "o {}", cube.name);
                let m = cache.cube_matrix(cube);
                let (f, t) = bb_core::transform::cube_local_bounds(cube);
                for dir in FaceDirection::ALL {
                    let face = cube.face(dir);
                    if face.texture == FaceTexture::Disabled || !face.enabled {
                        continue;
                    }
                    let tex = match &face.texture {
                        FaceTexture::Texture(u) => project.texture(*u),
                        _ => None,
                    };
                    let (uw, uh) = project.uv_size(tex);
                    let corners = bb_render::mesh::face_corners(dir, f, t);
                    let uvs = bb_render::mesh::face_uv_corners(cube, dir);
                    set_mtl(&mut obj, &face.texture, &mut used);
                    for c in corners {
                        let p = m.transform_point3(c);
                        let _ = writeln!(
                            obj,
                            "v {:.5} {:.5} {:.5}",
                            p.x / 16.0,
                            p.y / 16.0,
                            p.z / 16.0
                        );
                    }
                    for uv in uvs {
                        let _ = writeln!(obj, "vt {:.6} {:.6}", uv[0] / uw, 1.0 - uv[1] / uh);
                    }
                    // Corners are TL, TR, BL, BR: the polygon is 0 2 3 1.
                    let _ = writeln!(
                        obj,
                        "f {}/{} {}/{} {}/{} {}/{}",
                        nv + 1,
                        nt + 1,
                        nv + 3,
                        nt + 3,
                        nv + 4,
                        nt + 4,
                        nv + 2,
                        nt + 2
                    );
                    nv += 4;
                    nt += 4;
                }
            }
            Element::Mesh(mesh) => {
                let _ = writeln!(obj, "o {}", mesh.name);
                let m = cache.mesh_matrix(mesh);
                let index: std::collections::HashMap<&str, usize> = mesh
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(i, (k, _))| (k.as_str(), nv + i + 1))
                    .collect();
                for (_, p) in &mesh.vertices {
                    let w = m.transform_point3(Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
                    let _ = writeln!(
                        obj,
                        "v {:.5} {:.5} {:.5}",
                        w.x / 16.0,
                        w.y / 16.0,
                        w.z / 16.0
                    );
                }
                nv += mesh.vertices.len();
                for (_, face) in &mesh.faces {
                    if face.texture == FaceTexture::Disabled {
                        continue;
                    }
                    let tex = match &face.texture {
                        FaceTexture::Texture(u) => project.texture(*u),
                        _ => None,
                    };
                    let (uw, uh) = project.uv_size(tex);
                    set_mtl(&mut obj, &face.texture, &mut used);
                    let sorted = mesh.sorted_vertices(face);
                    let mut line = String::from("f");
                    for k in &sorted {
                        let uv = face.uv_of(k);
                        let _ = writeln!(obj, "vt {:.6} {:.6}", uv[0] / uw, 1.0 - uv[1] / uh);
                        nt += 1;
                        let _ = write!(line, " {}/{}", index.get(k).copied().unwrap_or(1), nt);
                    }
                    let _ = writeln!(obj, "{line}");
                }
            }
            Element::Other(_) => {}
        }
    }
    let _ = writeln!(
        mtl,
        "# Exported by Blockrust\nnewmtl none\nKd 0.8 0.8 0.8\n"
    );
    for (i, u) in used.iter().enumerate() {
        let _ = writeln!(mtl, "newmtl m_{i}\nKd 1 1 1\nKs 0 0 0\nillum 1");
        if let Some(png) = texture_png(project, *u) {
            let file = format!("{stem}_{i}.png");
            std::fs::write(dir.join(&file), png).map_err(|e| e.to_string())?;
            written.push(dir.join(&file).display().to_string());
            // Nearest filtering keeps the flat palette crisp in most viewers.
            let _ = writeln!(mtl, "map_Kd {file}");
        }
        let _ = writeln!(mtl);
    }
    std::fs::write(path, obj).map_err(|e| e.to_string())?;
    let mtl_path = dir.join(format!("{stem}.mtl"));
    std::fs::write(&mtl_path, mtl).map_err(|e| e.to_string())?;
    written.push(mtl_path.display().to_string());
    Ok(written)
}
