//! CPU side of the viewport: builds triangles for cubes and lines for the
//! grid and selection outlines. Ported from Blockbench's cube preview
//! controller (`updateGeometry`, `updateFaces`, `updateUV`) and
//! `BufferGeometry.setShape` in `js/util/three_custom.js`.

use bb_core::element::{Cube, FaceDirection, FaceTexture};
use bb_core::transform::{TransformCache, cube_local_bounds};
use bb_core::{Project, Uuid, marker_color};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    /// Linear RGB tint (marker color or white) with directional shading baked in.
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// A run of triangle indices drawn with one texture (`None` = untextured).
#[derive(Clone, Debug, PartialEq)]
pub struct Batch {
    pub texture: Option<Uuid>,
    pub indices: std::ops::Range<u32>,
}

/// Size of a texture image, used for animated texture strips.
#[derive(Clone, Copy, Debug)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

/// Mesh edit mode overlay: wireframe of the edited mesh and its selection.
#[derive(Clone, Debug, Default)]
pub struct MeshEditOverlay {
    pub mesh: Uuid,
    pub selected_vertices: Vec<String>,
    pub selected_faces: Vec<String>,
    pub selected_edges: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct SceneOptions {
    pub selected: Vec<Uuid>,
    pub mesh_edit: Option<MeshEditOverlay>,
    pub show_grid: bool,
    /// Draws faces with marker colors instead of textures ("solid" view).
    pub solid: bool,
    /// Animation pose applied to the bones.
    pub pose: Option<bb_core::Pose>,
    /// Transform of the whole model (Display mode previews).
    pub model_matrix: Option<Mat4>,
}

impl Default for SceneOptions {
    fn default() -> Self {
        SceneOptions {
            selected: Vec::new(),
            mesh_edit: None,
            show_grid: true,
            solid: false,
            pose: None,
            model_matrix: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SceneMesh {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    /// Lines drawn with depth testing (grid).
    pub lines: Vec<LineVertex>,
    /// Lines drawn on top of everything (selection outlines).
    pub overlay_lines: Vec<LineVertex>,
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Directional shading: up 1.0, down 0.5, north/south 0.8, east/west 0.65.
fn shade(normal: Vec3) -> f32 {
    (0.75 + 0.25 * normal.y + 0.05 * normal.z.abs() - 0.1 * normal.x.abs()).clamp(0.3, 1.0)
}

/// The four corners of a face, in `setShape` order.
pub fn face_corners(dir: FaceDirection, f: Vec3, t: Vec3) -> [Vec3; 4] {
    let p = Vec3::new;
    match dir {
        FaceDirection::East => [
            p(t.x, t.y, t.z),
            p(t.x, t.y, f.z),
            p(t.x, f.y, t.z),
            p(t.x, f.y, f.z),
        ],
        FaceDirection::West => [
            p(f.x, t.y, f.z),
            p(f.x, t.y, t.z),
            p(f.x, f.y, f.z),
            p(f.x, f.y, t.z),
        ],
        FaceDirection::Up => [
            p(f.x, t.y, f.z),
            p(t.x, t.y, f.z),
            p(f.x, t.y, t.z),
            p(t.x, t.y, t.z),
        ],
        FaceDirection::Down => [
            p(f.x, f.y, t.z),
            p(t.x, f.y, t.z),
            p(f.x, f.y, f.z),
            p(t.x, f.y, f.z),
        ],
        FaceDirection::South => [
            p(f.x, t.y, t.z),
            p(t.x, t.y, t.z),
            p(f.x, f.y, t.z),
            p(t.x, f.y, t.z),
        ],
        FaceDirection::North => [
            p(t.x, t.y, f.z),
            p(f.x, t.y, f.z),
            p(t.x, f.y, f.z),
            p(f.x, f.y, f.z),
        ],
    }
}

/// UVs for the four corners, as in Blockbench's `updateUV` (without the
/// three.js V flip, since wgpu textures start at the top).
fn face_uvs(
    cube: &Cube,
    uv: [f64; 4],
    rotation: f64,
    size: (f64, f64),
    frames: f64,
) -> [[f32; 2]; 4] {
    let mut uv = uv;
    if cube.box_uv {
        // Shrink box UV faces slightly to avoid texture bleeding.
        for i in 0..2 {
            let margin = if uv[i] > uv[i + 2] {
                -1.0 / 64.0
            } else {
                1.0 / 64.0
            };
            uv[i] += margin;
            uv[i + 2] -= margin;
        }
    }
    let (pw, ph) = (size.0, size.1 * frames);
    let u = |x: f64| (x / pw) as f32;
    let v = |y: f64| (y / ph) as f32;
    let mut arr = [
        [u(uv[0]), v(uv[1])],
        [u(uv[2]), v(uv[1])],
        [u(uv[0]), v(uv[3])],
        [u(uv[2]), v(uv[3])],
    ];
    let mut rot = rotation;
    while rot > 0.0 {
        let a = arr[0];
        arr[0] = arr[2];
        arr[2] = arr[3];
        arr[3] = arr[1];
        arr[1] = a;
        rot -= 90.0;
    }
    arr
}

/// UVs of the four face corners in texture pixels (rotation applied), in
/// the same order as [`face_corners`].
pub fn face_uv_corners(cube: &Cube, dir: FaceDirection) -> [[f64; 2]; 4] {
    let uv = cube.effective_uv(dir);
    let mut arr = [
        [uv[0], uv[1]],
        [uv[2], uv[1]],
        [uv[0], uv[3]],
        [uv[2], uv[3]],
    ];
    let mut rot = cube.face(dir).rotation;
    while rot > 0.0 {
        let a = arr[0];
        arr[0] = arr[2];
        arr[2] = arr[3];
        arr[3] = arr[1];
        arr[1] = a;
        rot -= 90.0;
    }
    arr
}

/// The 12 edges of a box given its 8 corners in `cube_corners` order.
const BOX_EDGES: [(usize, usize); 12] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (0, 2),
    (1, 3),
    (4, 6),
    (5, 7),
    (0, 4),
    (1, 5),
    (2, 6),
    (3, 7),
];

pub const SELECTION_COLOR: [f32; 4] = [0.25, 0.62, 1.0, 1.0];

impl SceneMesh {
    /// Builds the scene. `image_size` returns the pixel size of a texture's
    /// image when it is loaded (needed for animated strips).
    pub fn build(
        project: &Project,
        options: &SceneOptions,
        image_size: &dyn Fn(Uuid) -> Option<ImageSize>,
    ) -> SceneMesh {
        let mut scene = SceneMesh::default();
        // Collect quads per texture so each texture is bound once.
        let mut quads: Vec<(Option<Uuid>, [MeshVertex; 4])> =
            Vec::with_capacity(project.elements.len() * 6);
        let transforms = TransformCache::with_pose(project, options.pose.as_ref());
        let selected: std::collections::HashSet<Uuid> = options.selected.iter().copied().collect();
        let mut tris: Vec<(Option<Uuid>, [MeshVertex; 3])> = Vec::new();

        for element in &project.elements {
            if let Some(mesh) = element.as_mesh() {
                if mesh.visibility && transforms.parents_visible(mesh.uuid) {
                    add_mesh(
                        &mut scene,
                        &mut tris,
                        project,
                        &transforms,
                        mesh,
                        options,
                        selected.contains(&mesh.uuid),
                    );
                }
                continue;
            }
            let Some(cube) = element.as_cube() else {
                continue;
            };
            if !cube.visibility || !transforms.parents_visible(cube.uuid) {
                continue;
            }
            let matrix = transforms.cube_matrix(cube);
            let (from, to) = cube_local_bounds(cube);
            let normal_matrix = Mat4::from_quat(matrix.to_scale_rotation_translation().1);
            let marker = marker_color(cube.color).map(srgb_to_linear);

            for dir in FaceDirection::ALL {
                let face = cube.face(dir);
                if face.texture == FaceTexture::Disabled || !face.enabled {
                    continue;
                }
                let texture = match (&face.texture, options.solid) {
                    (FaceTexture::Texture(u), false) => project.texture(*u).filter(|t| t.visible),
                    _ => None,
                };
                let normal = normal_matrix.transform_vector3(Vec3::from(dir.normal()));
                let s = if cube.shade { shade(normal) } else { 1.0 };
                let tint = match texture {
                    Some(_) => [s, s, s, 1.0],
                    None => [marker[0] * s, marker[1] * s, marker[2] * s, 1.0],
                };
                let size = project.uv_size(texture);
                let frames = texture
                    .filter(|_| project.has_animated_textures())
                    .and_then(|t| image_size(t.uuid))
                    .map(|img| {
                        let ratio = img.width as f64 / img.height.max(1) as f64;
                        ((size.0 / size.1) / ratio - 0.05).ceil().max(1.0)
                    })
                    .unwrap_or(1.0);
                let uvs = face_uvs(cube, cube.effective_uv(dir), face.rotation, size, frames);
                let corners = face_corners(dir, from, to);
                let mut quad = [MeshVertex::default(); 4];
                for i in 0..4 {
                    quad[i] = MeshVertex {
                        position: matrix.transform_point3(corners[i]).into(),
                        uv: uvs[i],
                        color: tint,
                    };
                }
                quads.push((texture.map(|t| t.uuid), quad));
            }

            if selected.contains(&cube.uuid) {
                let corners =
                    bb_core::transform::cube_corners(cube).map(|c| matrix.transform_point3(c));
                for (a, b) in BOX_EDGES {
                    scene.overlay_lines.push(LineVertex {
                        position: corners[a].into(),
                        color: SELECTION_COLOR,
                    });
                    scene.overlay_lines.push(LineVertex {
                        position: corners[b].into(),
                        color: SELECTION_COLOR,
                    });
                }
            }
        }

        quads.sort_by_key(|(t, _)| *t);
        tris.sort_by_key(|(t, _)| *t);
        let mut tri_iter = tris.into_iter().peekable();
        let mut push_tris_until = |scene: &mut SceneMesh, limit: Option<Option<Uuid>>| {
            while let Some((texture, _)) = tri_iter.peek() {
                if limit.is_some_and(|l| *texture >= l) {
                    break;
                }
                let (texture, tri) = tri_iter.next().expect("peeked");
                let base = scene.vertices.len() as u32;
                scene.vertices.extend_from_slice(&tri);
                let start = scene.indices.len() as u32;
                scene.indices.extend_from_slice(&[base, base + 1, base + 2]);
                let end = scene.indices.len() as u32;
                match scene.batches.last_mut() {
                    Some(b) if b.texture == texture => b.indices.end = end,
                    _ => scene.batches.push(Batch {
                        texture,
                        indices: start..end,
                    }),
                }
            }
        };
        let mut last_texture = None;
        for (texture, quad) in quads {
            if last_texture != Some(texture) {
                // Mesh triangles of textures sorting before this one first,
                // so each texture still forms one contiguous batch.
                push_tris_until(&mut scene, Some(texture));
                last_texture = Some(texture);
            }
            let base = scene.vertices.len() as u32;
            scene.vertices.extend_from_slice(&quad);
            let start = scene.indices.len() as u32;
            // Same triangle order as Blockbench: (0,2,1) (2,3,1).
            scene.indices.extend_from_slice(&[
                base,
                base + 2,
                base + 1,
                base + 2,
                base + 3,
                base + 1,
            ]);
            let end = scene.indices.len() as u32;
            match scene.batches.last_mut() {
                Some(b) if b.texture == texture => b.indices.end = end,
                _ => scene.batches.push(Batch {
                    texture,
                    indices: start..end,
                }),
            }
        }

        push_tris_until(&mut scene, None);

        if let Some(m) = options.model_matrix {
            for v in &mut scene.vertices {
                v.position = m.transform_point3(Vec3::from(v.position)).to_array();
            }
            for l in &mut scene.overlay_lines {
                l.position = m.transform_point3(Vec3::from(l.position)).to_array();
            }
        }

        if options.show_grid {
            scene.add_grid(project);
        }
        scene
    }

    fn add_grid(&mut self, project: &Project) {
        // Java block models live in 0..16; entity models are centred on 0.
        let (lo, hi) = if project.meta.model_format == "java_block" {
            (0.0, 16.0)
        } else {
            (-8.0, 8.0)
        };
        let minor = [0.05, 0.053, 0.064, 1.0];
        let major = [0.11, 0.115, 0.135, 1.0];
        let mut line = |a: Vec3, b: Vec3, c: [f32; 4]| {
            self.lines.push(LineVertex {
                position: a.into(),
                color: c,
            });
            self.lines.push(LineVertex {
                position: b.into(),
                color: c,
            });
        };
        for i in 0..=16 {
            let p = lo + i as f32;
            let c = if i == 0 || i == 16 { major } else { minor };
            line(Vec3::new(p, 0.0, lo), Vec3::new(p, 0.0, hi), c);
            line(Vec3::new(lo, 0.0, p), Vec3::new(hi, 0.0, p), c);
        }
        // Axis hints at the origin: X red, Z blue (Blockbench colors).
        let o = Vec3::new(lo, 0.001, lo);
        line(o, o + Vec3::X * 2.0, [0.9, 0.2, 0.25, 1.0]);
        line(o, o + Vec3::Z * 2.0, [0.2, 0.4, 0.95, 1.0]);
    }
}

pub const WIRE_COLOR: [f32; 4] = [0.85, 0.85, 0.9, 0.55];
pub const FACE_SELECTION_COLOR: [f32; 4] = [1.0, 0.62, 0.2, 1.0];

#[allow(clippy::too_many_arguments)]
fn add_mesh(
    scene: &mut SceneMesh,
    tris: &mut Vec<(Option<Uuid>, [MeshVertex; 3])>,
    project: &Project,
    transforms: &TransformCache,
    mesh: &bb_core::Mesh,
    options: &SceneOptions,
    selected: bool,
) {
    let matrix = transforms.mesh_matrix(mesh);
    let normal_matrix = Mat4::from_quat(matrix.to_scale_rotation_translation().1);
    let marker = marker_color(mesh.color).map(srgb_to_linear);
    let world = |key: &str| {
        let p = mesh.vertex(key).unwrap_or_default();
        matrix.transform_point3(Vec3::new(p.x as f32, p.y as f32, p.z as f32))
    };
    for (_, face) in &mesh.faces {
        if face.texture == FaceTexture::Disabled {
            continue;
        }
        let texture = match (&face.texture, options.solid) {
            (FaceTexture::Texture(u), false) => project.texture(*u).filter(|t| t.visible),
            _ => None,
        };
        let n = mesh.normal(face);
        let normal = normal_matrix.transform_vector3(Vec3::new(n.x as f32, n.y as f32, n.z as f32));
        let s = shade(normal);
        let tint = match texture {
            Some(_) => [s, s, s, 1.0],
            None => [marker[0] * s, marker[1] * s, marker[2] * s, 1.0],
        };
        let (pw, ph) = project.uv_size(texture);
        for tri in mesh.triangles(face) {
            let v = tri.map(|k| {
                let uv = face.uv_of(k);
                MeshVertex {
                    position: world(k).into(),
                    uv: [(uv[0] / pw) as f32, (uv[1] / ph) as f32],
                    color: tint,
                }
            });
            tris.push((texture.map(|t| t.uuid), v));
        }
    }
    let editing = options.mesh_edit.as_ref().filter(|e| e.mesh == mesh.uuid);
    if selected || editing.is_some() {
        for (key, face) in &mesh.faces {
            let face_selected = editing.is_some_and(|e| e.selected_faces.contains(key));
            let color = if face_selected {
                FACE_SELECTION_COLOR
            } else if editing.is_some() {
                WIRE_COLOR
            } else {
                SELECTION_COLOR
            };
            let sorted = mesh.sorted_vertices(face);
            for i in 0..sorted.len() {
                let (a, b) = (sorted[i], sorted[(i + 1) % sorted.len()]);
                scene.overlay_lines.push(LineVertex {
                    position: world(a).into(),
                    color,
                });
                scene.overlay_lines.push(LineVertex {
                    position: world(b).into(),
                    color,
                });
            }
        }
        // Selected edges on top, thick enough to see: drawn twice slightly apart.
        if let Some(e) = editing {
            for (a, b) in &e.selected_edges {
                scene.overlay_lines.push(LineVertex {
                    position: world(a).into(),
                    color: FACE_SELECTION_COLOR,
                });
                scene.overlay_lines.push(LineVertex {
                    position: world(b).into(),
                    color: FACE_SELECTION_COLOR,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::{Element, Texture};

    fn no_images(_: Uuid) -> Option<ImageSize> {
        None
    }

    #[test]
    fn cube_produces_six_quads() {
        let mut p = Project::new("free");
        p.add_element(Element::Cube(Cube::default()), None);
        let scene = SceneMesh::build(
            &p,
            &SceneOptions {
                show_grid: false,
                ..Default::default()
            },
            &no_images,
        );
        assert_eq!(scene.vertices.len(), 24);
        assert_eq!(scene.indices.len(), 36);
        assert_eq!(scene.batches.len(), 1);
        assert!(scene.lines.is_empty());
    }

    #[test]
    fn disabled_faces_and_hidden_cubes_are_skipped() {
        let mut p = Project::new("free");
        let mut c = Cube::default();
        c.face_mut(FaceDirection::Down).texture = FaceTexture::Disabled;
        p.add_element(Element::Cube(c), None);
        p.add_element(
            Element::Cube(Cube {
                visibility: false,
                ..Default::default()
            }),
            None,
        );
        let scene = SceneMesh::build(&p, &SceneOptions::default(), &no_images);
        assert_eq!(scene.vertices.len(), 20);
    }

    #[test]
    fn faces_are_batched_by_texture() {
        let mut p = Project::new("java_block");
        let tex = Texture::default();
        let tid = tex.uuid;
        p.textures.push(tex);
        let mut c = Cube::default();
        for dir in [FaceDirection::North, FaceDirection::Up] {
            c.face_mut(dir).texture = FaceTexture::Texture(tid);
            c.face_mut(dir).uv = [0.0, 0.0, 16.0, 16.0];
        }
        p.add_element(Element::Cube(c), None);
        let scene = SceneMesh::build(&p, &SceneOptions::default(), &no_images);
        assert_eq!(scene.batches.len(), 2);
        let textured = scene
            .batches
            .iter()
            .find(|b| b.texture == Some(tid))
            .unwrap();
        assert_eq!(textured.indices.len(), 12);
    }

    #[test]
    fn uv_rotation_rotates_corners() {
        let c = Cube::default();
        let plain = face_uvs(&c, [0.0, 0.0, 16.0, 16.0], 0.0, (16.0, 16.0), 1.0);
        assert_eq!(plain, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]]);
        let rotated = face_uvs(&c, [0.0, 0.0, 16.0, 16.0], 90.0, (16.0, 16.0), 1.0);
        assert_eq!(rotated, [[0.0, 1.0], [0.0, 0.0], [1.0, 1.0], [1.0, 0.0]]);
    }

    #[test]
    fn meshes_and_cubes_share_texture_batches() {
        let mut p = Project::new("free");
        let tex = Texture::default();
        let tid = tex.uuid;
        p.textures.push(tex);
        let mut mesh = bb_core::Mesh::cube(4.0, 16.0);
        for (_, f) in mesh.faces.iter_mut() {
            f.texture = FaceTexture::Texture(tid);
        }
        p.add_element(Element::Mesh(mesh), None);
        let mut c = Cube::default();
        for f in c.faces.iter_mut() {
            f.texture = FaceTexture::Texture(tid);
        }
        p.add_element(Element::Cube(c), None);
        p.add_element(Element::Cube(Cube::default()), None);
        let scene = SceneMesh::build(&p, &SceneOptions::default(), &no_images);
        // One untextured batch (second cube) and one textured batch (mesh + first cube).
        assert_eq!(scene.batches.len(), 2, "{:?}", scene.batches);
        assert_eq!(scene.indices.len(), 36 * 2 + 12 * 3);
    }

    #[test]
    fn selection_draws_twelve_edges() {
        let mut p = Project::new("free");
        let id = p.add_element(Element::Cube(Cube::default()), None);
        let scene = SceneMesh::build(
            &p,
            &SceneOptions {
                selected: vec![id],
                ..Default::default()
            },
            &no_images,
        );
        assert_eq!(scene.overlay_lines.len(), 24);
    }
}
