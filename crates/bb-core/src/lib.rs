//! Core data model of Blockrust.
//!
//! The structures here mirror what Blockbench stores in a `.bbmodel` file
//! (see `js/outliner/types/cube.js`, `group.js` and `texturing/textures.js`
//! in the Blockbench sources) so that projects survive an open/save round
//! trip. Every struct keeps the fields it does not understand in an `extra`
//! map, which is written back untouched.

pub mod animation;
pub mod controller;
pub mod element;
pub mod group;
pub mod mesh;
pub mod outliner;
pub mod project;
pub mod texture;
pub mod transform;

pub use animation::{Animation, Animator, BonePose, DataPoint, Interpolation, Keyframe, Pose};
pub use element::{Cube, CubeFace, Element, FaceDirection, FaceTexture, OtherElement};
pub use group::Group;
pub use mesh::{Mesh, MeshFace};
pub use outliner::OutlinerNode;
pub use project::{Meta, Project, Resolution};
pub use texture::Texture;
pub use uuid::Uuid;

/// Untyped JSON fields that are carried through unchanged.
pub type Extra = serde_json::Map<String, serde_json::Value>;

/// A 3D vector in Blockbench units (1 block = 16 units).
pub type Vec3d = [f64; 3];

/// Creates a fresh random UUID, as Blockbench does with `guid()`.
pub fn new_uuid() -> Uuid {
    Uuid::new_v4()
}

/// Pastel marker colors used by Blockbench for untextured elements
/// (`markerColors` in `js/marker_colors.ts`), as sRGB bytes.
pub const MARKER_COLORS: [[u8; 3]; 10] = [
    [0xA2, 0xEB, 0xFF], // light_blue
    [0xFF, 0xF8, 0x99], // yellow
    [0xF1, 0xBB, 0x75], // orange
    [0xFF, 0x9B, 0x97], // red
    [0xC5, 0xA6, 0xE8], // purple
    [0xA6, 0xC8, 0xFF], // blue
    [0x7B, 0xFF, 0xA3], // green
    [0xBD, 0xFF, 0xA6], // lime
    [0xFF, 0xA5, 0xD5], // pink
    [0xE0, 0xE9, 0xFB], // silver
];

/// Marker color for an element's `color` index (wraps like Blockbench).
pub fn marker_color(index: i64) -> [u8; 3] {
    MARKER_COLORS[index.rem_euclid(MARKER_COLORS.len() as i64) as usize]
}
