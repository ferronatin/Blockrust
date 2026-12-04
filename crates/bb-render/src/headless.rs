//! Rendering without a window: screenshots, thumbnails and GPU tests.

use std::path::Path;

use bb_core::Project;
use glam::Vec3;

use crate::{OrbitCamera, SceneMesh, SceneOptions, Viewport};

/// Creates a device on any available adapter (a software one is fine).
pub fn device() -> Result<(wgpu::Device, wgpu::Queue, String), String> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .map_err(|e| format!("no GPU adapter: {e}"))?;
    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("blockrust headless"),
        required_limits:
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    }))
    .map_err(|e| format!("cannot create device: {e}"))?;
    Ok((device, queue, format!("{} ({:?})", info.name, info.backend)))
}

/// Points the camera at the model like Blockbench's "fit to view".
pub fn framed_camera(project: &Project) -> OrbitCamera {
    let mut camera = OrbitCamera::default();
    if let Some((min, max)) = project.bounds() {
        camera.frame(Vec3::from(min), Vec3::from(max));
    }
    camera
}

/// Renders a project to an image.
pub fn render_project(
    project: &Project,
    project_dir: Option<&Path>,
    size: [u32; 2],
    camera: Option<OrbitCamera>,
) -> Result<image::RgbaImage, String> {
    let (device, queue, _) = device()?;
    let mut viewport = Viewport::new(&device, &queue);
    viewport.sync_textures(&device, &queue, project, project_dir);
    let scene = SceneMesh::build(project, &SceneOptions::default(), &|u| {
        viewport.image_size(u)
    });
    viewport.upload_scene(&device, &queue, &scene);
    let camera = camera.unwrap_or_else(|| framed_camera(project));
    viewport.render(&device, &queue, size, &camera);
    viewport
        .read_pixels(&device, &queue)
        .ok_or_else(|| "readback failed".into())
}

/// A device kept between renders (creating one takes much longer than a
/// render), e.g. for a server that renders previews on request.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    viewport: Viewport,
    pub adapter: String,
}

impl Renderer {
    pub fn new() -> Result<Renderer, String> {
        let (device, queue, adapter) = device()?;
        let viewport = Viewport::new(&device, &queue);
        Ok(Renderer {
            device,
            queue,
            viewport,
            adapter,
        })
    }

    /// Renders `project` (optionally posed by an animation) to an image.
    pub fn render(
        &mut self,
        project: &Project,
        project_dir: Option<&Path>,
        size: [u32; 2],
        camera: &OrbitCamera,
        options: &SceneOptions,
    ) -> Result<image::RgbaImage, String> {
        self.viewport
            .sync_textures(&self.device, &self.queue, project, project_dir);
        let viewport = &self.viewport;
        let scene = SceneMesh::build(project, options, &|u| viewport.image_size(u));
        self.viewport
            .upload_scene(&self.device, &self.queue, &scene);
        self.viewport
            .render(&self.device, &self.queue, size, camera);
        self.viewport
            .read_pixels(&self.device, &self.queue)
            .ok_or_else(|| "readback failed".into())
    }
}
