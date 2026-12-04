//! Viewport rendering for Blockrust.
//!
//! * [`mesh`] turns a [`bb_core::Project`] into vertex data on the CPU (pure,
//!   testable, no GPU needed), following Blockbench's cube preview controller.
//! * [`gpu::Viewport`] uploads that data and draws it with wgpu into an
//!   offscreen texture, which the app shows as an egui image.
//! * [`pick`] finds the cube under the mouse with a ray test.

pub mod camera;
pub mod gpu;
pub mod headless;
pub mod mesh;
pub mod pick;
pub mod textures;

pub use camera::OrbitCamera;
pub use gpu::Viewport;
pub use mesh::{SceneMesh, SceneOptions};
