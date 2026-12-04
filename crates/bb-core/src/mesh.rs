//! Polygon meshes, ported from Blockbench's `js/outliner/types/mesh.js`.
//!
//! A mesh stores vertices by short string keys (as in the `.bbmodel` file)
//! and faces as lists of those keys with a UV per vertex, in texture pixels.
//! Vertex positions are relative to `origin` and rotated by `rotation`,
//! exactly like cubes.

use glam::DVec3;

use crate::element::FaceTexture;
use crate::{Extra, Uuid, Vec3d, new_uuid};

/// Ordered list of `(key, value)` pairs: keeps the file order and is fast
/// for the small sizes meshes have.
pub type Keyed<T> = Vec<(String, T)>;

pub fn keyed_get<'a, T>(list: &'a Keyed<T>, key: &str) -> Option<&'a T> {
    list.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub fn keyed_get_mut<'a, T>(list: &'a mut Keyed<T>, key: &str) -> Option<&'a mut T> {
    list.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// Sets `key` to `value`, appending it if missing.
pub fn keyed_set<T>(list: &mut Keyed<T>, key: &str, value: T) {
    match keyed_get_mut(list, key) {
        Some(v) => *v = value,
        None => list.push((key.to_owned(), value)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeshFace {
    /// Vertex keys. Quads are stored in "sorted" order like Blockbench saves them.
    pub vertices: Vec<String>,
    /// UV per vertex key, in texture pixels.
    pub uv: Keyed<[f64; 2]>,
    pub texture: FaceTexture,
    pub extra: Extra,
}

impl MeshFace {
    pub fn new(vertices: Vec<String>) -> MeshFace {
        let uv = vertices.iter().map(|k| (k.clone(), [0.0, 0.0])).collect();
        MeshFace {
            vertices,
            uv,
            texture: FaceTexture::Blank,
            extra: Extra::new(),
        }
    }

    pub fn uv_of(&self, key: &str) -> [f64; 2] {
        keyed_get(&self.uv, key).copied().unwrap_or([0.0, 0.0])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    pub uuid: Uuid,
    pub name: String,
    pub origin: Vec3d,
    pub rotation: Vec3d,
    pub color: i64,
    pub visibility: bool,
    pub export: bool,
    pub locked: bool,
    /// `"flat"` or `"smooth"`.
    pub shading: String,
    pub vertices: Keyed<Vec3d>,
    pub faces: Keyed<MeshFace>,
    pub extra: Extra,
}

impl Default for Mesh {
    fn default() -> Self {
        Mesh {
            uuid: new_uuid(),
            name: "mesh".into(),
            origin: [0.0; 3],
            rotation: [0.0; 3],
            color: 0,
            visibility: true,
            export: true,
            locked: false,
            shading: "flat".into(),
            vertices: Vec::new(),
            faces: Vec::new(),
            extra: Extra::new(),
        }
    }
}

fn dv(a: Vec3d) -> DVec3 {
    DVec3::from_array(a)
}

/// Short random key like Blockbench's `bbuid(4)`.
fn random_key(taken: impl Fn(&str) -> bool) -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    loop {
        let bytes = new_uuid().into_bytes();
        let key: String = bytes[..4]
            .iter()
            .map(|b| CHARS[*b as usize % CHARS.len()] as char)
            .collect();
        if !taken(&key) {
            return key;
        }
    }
}

impl Mesh {
    pub fn vertex(&self, key: &str) -> Option<DVec3> {
        keyed_get(&self.vertices, key).map(|v| dv(*v))
    }

    pub fn face(&self, key: &str) -> Option<&MeshFace> {
        keyed_get(&self.faces, key)
    }

    pub fn add_vertex(&mut self, pos: Vec3d) -> String {
        let key = random_key(|k| keyed_get(&self.vertices, k).is_some());
        self.vertices.push((key.clone(), pos));
        key
    }

    pub fn add_face(&mut self, face: MeshFace) -> String {
        let key = random_key(|k| keyed_get(&self.faces, k).is_some());
        self.faces.push((key.clone(), face));
        key
    }

    /// Quad vertices in drawing order (`MeshFace.getSortedVertices`): the
    /// stored order may be "crossed", in which case two corners are swapped.
    pub fn sorted_vertices<'a>(&self, face: &'a MeshFace) -> Vec<&'a str> {
        let v: Vec<&str> = face.vertices.iter().map(String::as_str).collect();
        if v.len() != 4 {
            return v;
        }
        let p = |k: &str| self.vertex(k).unwrap_or_default();
        // Is `check` on the other side of the line base1-base2 than `top`?
        let test = |base1: DVec3, base2: DVec3, top: DVec3, check: DVec3| {
            let line = base2 - base1;
            let t = if line.length_squared() > 0.0 {
                (top - base1).dot(line) / line.length_squared()
            } else {
                0.0
            };
            let closest = base1 + line * t;
            let normal = closest - top;
            let len = normal.length();
            if len == 0.0 {
                return false;
            }
            (normal / len).dot(check - base2) > 0.0
        };
        if test(p(v[1]), p(v[2]), p(v[0]), p(v[3])) {
            vec![v[2], v[0], v[1], v[3]]
        } else if test(p(v[0]), p(v[1]), p(v[2]), p(v[3])) {
            vec![v[0], v[2], v[1], v[3]]
        } else {
            v
        }
    }

    /// Triangles of a face as vertex keys, in Blockbench's winding.
    pub fn triangles<'a>(&self, face: &'a MeshFace) -> Vec<[&'a str; 3]> {
        let s = self.sorted_vertices(face);
        match s.len() {
            0..=2 => Vec::new(),
            3 => vec![[s[0], s[1], s[2]]],
            4 => vec![[s[0], s[1], s[2]], [s[0], s[2], s[3]]],
            // N-gons (not created by Blockbench, but tolerated): a fan.
            n => (1..n - 1).map(|i| [s[0], s[i], s[i + 1]]).collect(),
        }
    }

    /// Unit normal of a face in local space (`getNormal(true)`).
    pub fn normal(&self, face: &MeshFace) -> DVec3 {
        let s = self.sorted_vertices(face);
        if s.len() < 3 {
            return DVec3::ZERO;
        }
        let base = self.vertex(s[0]).unwrap_or_default();
        let a = self.vertex(s[1]).unwrap_or_default() - base;
        let b = self.vertex(s[2]).unwrap_or_default() - base;
        a.cross(b).normalize_or_zero()
    }

    /// Centre of a set of vertices (local space).
    pub fn center_of<'a>(&self, keys: impl IntoIterator<Item = &'a str>) -> Option<DVec3> {
        let mut sum = DVec3::ZERO;
        let mut n = 0.0;
        for k in keys {
            if let Some(p) = self.vertex(k) {
                sum += p;
                n += 1.0;
            }
        }
        (n > 0.0).then(|| sum / n)
    }

    // ------------------------------------------------------------ primitives --

    /// A box from -size/2..size/2 on X/Z and 0..size on Y (Blockbench's default
    /// mesh), with each face mapped to the full `uv_size` square.
    pub fn cube(size: f64, uv_size: f64) -> Mesh {
        let mut m = Mesh::default();
        let h = size / 2.0;
        let k: Vec<String> = [
            [h, size, h],
            [h, size, -h],
            [h, 0.0, h],
            [h, 0.0, -h],
            [-h, size, h],
            [-h, size, -h],
            [-h, 0.0, h],
            [-h, 0.0, -h],
        ]
        .into_iter()
        .map(|p| m.add_vertex(p))
        .collect();
        let quads = [
            [0, 2, 1, 3], // east
            [4, 5, 6, 7], // west
            [0, 1, 4, 5], // up
            [2, 6, 3, 7], // down
            [0, 4, 2, 6], // south
            [1, 3, 5, 7], // north
        ];
        for q in quads {
            let verts: Vec<String> = q.iter().map(|i| k[*i].clone()).collect();
            let mut face = MeshFace::new(verts.clone());
            face.uv = vec![
                (verts[0].clone(), [0.0, 0.0]),
                (verts[1].clone(), [0.0, uv_size]),
                (verts[2].clone(), [uv_size, 0.0]),
                (verts[3].clone(), [uv_size, uv_size]),
            ];
            m.add_face(face);
        }
        m.name = "cube".into();
        m
    }

    /// A flat square on the XZ plane.
    pub fn plane(size: f64, uv_size: f64) -> Mesh {
        let mut m = Mesh::default();
        let h = size / 2.0;
        let k: Vec<String> = [[-h, 0.0, -h], [h, 0.0, -h], [-h, 0.0, h], [h, 0.0, h]]
            .into_iter()
            .map(|p| m.add_vertex(p))
            .collect();
        let mut face = MeshFace::new(k.clone());
        face.uv = vec![
            (k[0].clone(), [0.0, 0.0]),
            (k[1].clone(), [uv_size, 0.0]),
            (k[2].clone(), [0.0, uv_size]),
            (k[3].clone(), [uv_size, uv_size]),
        ];
        m.add_face(face);
        m.name = "plane".into();
        m
    }

    /// A cylinder with `sides` quads around and an n-gon split into
    /// triangles on top and bottom.
    pub fn cylinder(radius: f64, height: f64, sides: usize, uv_size: f64) -> Mesh {
        let sides = sides.max(3);
        let mut m = Mesh::default();
        let mut bottom = Vec::new();
        let mut top = Vec::new();
        for i in 0..sides {
            let a = i as f64 / sides as f64 * std::f64::consts::TAU;
            let (x, z) = (a.cos() * radius, a.sin() * radius);
            bottom.push(m.add_vertex([x, 0.0, z]));
            top.push(m.add_vertex([x, height, z]));
        }
        let bc = m.add_vertex([0.0, 0.0, 0.0]);
        let tc = m.add_vertex([0.0, height, 0.0]);
        for i in 0..sides {
            let j = (i + 1) % sides;
            let u0 = i as f64 / sides as f64 * uv_size;
            let u1 = (i + 1) as f64 / sides as f64 * uv_size;
            let mut side = MeshFace::new(vec![
                top[i].clone(),
                top[j].clone(),
                bottom[j].clone(),
                bottom[i].clone(),
            ]);
            side.uv = vec![
                (top[i].clone(), [u0, 0.0]),
                (top[j].clone(), [u1, 0.0]),
                (bottom[j].clone(), [u1, uv_size]),
                (bottom[i].clone(), [u0, uv_size]),
            ];
            m.add_face(side);
            for (ring, center, flip) in [(&top, &tc, false), (&bottom, &bc, true)] {
                let (a, b) = if flip {
                    (&ring[j], &ring[i])
                } else {
                    (&ring[i], &ring[j])
                };
                let mut cap = MeshFace::new(vec![center.clone(), b.clone(), a.clone()]);
                let half = uv_size / 2.0;
                let uv = |k: &String| {
                    let p = m.vertex(k).unwrap_or_default();
                    [half + p.x / radius * half, half + p.z / radius * half]
                };
                cap.uv = vec![
                    (center.clone(), [half, half]),
                    (b.clone(), uv(b)),
                    (a.clone(), uv(a)),
                ];
                m.add_face(cap);
            }
        }
        m.name = "cylinder".into();
        m
    }

    // ---------------------------------------------------------------- editing --

    /// Moves vertices by `delta` (local space).
    pub fn translate_vertices(&mut self, keys: &[String], delta: Vec3d) {
        for (k, p) in self.vertices.iter_mut() {
            if keys.contains(k) {
                for i in 0..3 {
                    p[i] += delta[i];
                }
            }
        }
    }

    /// Removes faces, then vertices no face uses any more.
    pub fn delete_faces(&mut self, keys: &[String]) {
        self.faces.retain(|(k, _)| !keys.contains(k));
        self.remove_unused_vertices();
    }

    /// Removes vertices and every face that uses one of them.
    pub fn delete_vertices(&mut self, keys: &[String]) {
        self.faces
            .retain(|(_, f)| !f.vertices.iter().any(|v| keys.contains(v)));
        self.vertices.retain(|(k, _)| !keys.contains(k));
    }

    pub fn remove_unused_vertices(&mut self) {
        let used: std::collections::HashSet<&String> = self
            .faces
            .iter()
            .flat_map(|(_, f)| f.vertices.iter())
            .collect();
        let keep: Vec<bool> = self
            .vertices
            .iter()
            .map(|(k, _)| used.contains(k))
            .collect();
        let mut i = 0;
        self.vertices.retain(|_| {
            i += 1;
            keep[i - 1]
        });
    }

    /// Extrudes faces outwards by `distance` along their (averaged) normals
    /// and closes the gap with side quads, like Blockbench's
    /// "Extrude Selection" in face mode. New side faces are mapped to the
    /// full `uv_size` square. Returns the keys of the moved faces.
    pub fn extrude_faces(
        &mut self,
        face_keys: &[String],
        distance: f64,
        uv_size: f64,
    ) -> Vec<String> {
        let faces: Vec<(String, MeshFace)> = self
            .faces
            .iter()
            .filter(|(k, _)| face_keys.contains(k))
            .cloned()
            .collect();
        if faces.is_empty() {
            return Vec::new();
        }
        // New vertex for each vertex of the selected faces, pushed along the
        // average normal of the selected faces that use it.
        let mut originals: Vec<String> = Vec::new();
        for (_, f) in &faces {
            for v in &f.vertices {
                if !originals.contains(v) {
                    originals.push(v.clone());
                }
            }
        }
        let mut map: Vec<(String, String)> = Vec::new();
        for key in &originals {
            let mut dir = DVec3::ZERO;
            for (_, f) in &faces {
                if f.vertices.contains(key) {
                    dir += self.normal(f);
                }
            }
            let dir = dir.normalize_or(DVec3::Y);
            let pos = self.vertex(key).unwrap_or_default() + dir * distance;
            let new_key = self.add_vertex(pos.to_array());
            map.push((key.clone(), new_key));
        }
        let new_of = |k: &String| keyed_get(&map, k).cloned().unwrap_or_else(|| k.clone());

        // Boundary edges: used by exactly one selected face.
        let mut edges: Vec<(String, String, String)> = Vec::new(); // (a, b, face key)
        for (fk, f) in &faces {
            let s: Vec<String> = self
                .sorted_vertices(f)
                .iter()
                .map(|s| s.to_string())
                .collect();
            for i in 0..s.len() {
                let (a, b) = (s[i].clone(), s[(i + 1) % s.len()].clone());
                let shared = faces.iter().any(|(ok, of)| {
                    ok != fk && of.vertices.contains(&a) && of.vertices.contains(&b)
                });
                if !shared {
                    edges.push((a, b, fk.clone()));
                }
            }
        }
        for (a, b, fk) in edges {
            let src = keyed_get(&self.faces, &fk)
                .cloned()
                .unwrap_or_else(|| MeshFace::new(Vec::new()));
            let (na, nb) = (new_of(&a), new_of(&b));
            let mut side = MeshFace::new(vec![a.clone(), b.clone(), nb.clone(), na.clone()]);
            side.texture = src.texture.clone();
            let s = uv_size;
            side.uv = vec![
                (a.clone(), [0.0, s]),
                (b.clone(), [s, s]),
                (nb, [s, 0.0]),
                (na, [0.0, 0.0]),
            ];
            self.add_face(side);
        }
        // Move the selected faces onto the new vertices.
        for (fk, _) in &faces {
            if let Some(face) = keyed_get_mut(&mut self.faces, fk) {
                face.vertices = face.vertices.iter().map(new_of).collect();
                face.uv = face.uv.iter().map(|(k, uv)| (new_of(k), *uv)).collect();
            }
        }
        faces.into_iter().map(|(k, _)| k).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_closed_geometry() {
        let m = Mesh::cube(4.0, 16.0);
        assert_eq!(m.vertices.len(), 8);
        assert_eq!(m.faces.len(), 6);
        let tris: usize = m.faces.iter().map(|(_, f)| m.triangles(f).len()).sum();
        assert_eq!(tris, 12);
        // Normals point outwards (or consistently inwards): up face normal is ±Y.
        let up = &m.faces[2].1;
        assert!(m.normal(up).y.abs() > 0.99);
    }

    #[test]
    fn crossed_quad_is_sorted() {
        let mut m = Mesh::default();
        // Corners stored in "Z" order (0,1 top, 2,3 bottom) like Blockbench's default mesh.
        let a = m.add_vertex([0.0, 1.0, 0.0]);
        let b = m.add_vertex([1.0, 1.0, 0.0]);
        let c = m.add_vertex([0.0, 0.0, 0.0]);
        let d = m.add_vertex([1.0, 0.0, 0.0]);
        let face = MeshFace::new(vec![a.clone(), b.clone(), c.clone(), d.clone()]);
        let s = m.sorted_vertices(&face);
        // Sorted order walks around the quad: no diagonal between consecutive corners.
        for i in 0..4 {
            let p = m.vertex(s[i]).unwrap();
            let q = m.vertex(s[(i + 1) % 4]).unwrap();
            assert!((p - q).length() < 1.01, "{s:?}");
        }
    }

    #[test]
    fn extrude_top_face_adds_sides() {
        let mut m = Mesh::cube(2.0, 16.0);
        let top = m.faces[2].0.clone();
        let moved = m.extrude_faces(std::slice::from_ref(&top), 3.0, 16.0);
        assert_eq!(moved, vec![top.clone()]);
        assert_eq!(m.vertices.len(), 12);
        assert_eq!(m.faces.len(), 10);
        let face = m.face(&top).unwrap();
        for v in &face.vertices {
            assert!((m.vertex(v).unwrap().y - 5.0).abs() < 1e-9);
        }
    }

    #[test]
    fn delete_face_removes_orphans() {
        let mut m = Mesh::plane(2.0, 16.0);
        let key = m.faces[0].0.clone();
        m.delete_faces(&[key]);
        assert!(m.faces.is_empty());
        assert!(m.vertices.is_empty());
    }

    #[test]
    fn cylinder_counts() {
        let m = Mesh::cylinder(4.0, 8.0, 8, 16.0);
        assert_eq!(m.vertices.len(), 18);
        assert_eq!(m.faces.len(), 24);
    }
}
