//! GPU side of the viewport: draws a [`SceneMesh`] into an offscreen texture.

use std::collections::HashMap;
use std::path::Path;

use bb_core::{Project, Uuid};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::camera::OrbitCamera;
use crate::mesh::{Batch, ImageSize, LineVertex, MeshVertex, SceneMesh};
use crate::textures::{fingerprint, load_texture_image};

/// Holds sRGB-encoded values; the shader does the encoding (see shader.wgsl).
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
}

struct GpuTexture {
    fingerprint: u64,
    size: ImageSize,
    bind_group: wgpu::BindGroup,
    _texture: wgpu::Texture,
}

struct Target {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve: wgpu::Texture,
    resolve_view: wgpu::TextureView,
}

struct DynBuffer {
    buffer: wgpu::Buffer,
    capacity: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl DynBuffer {
    fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages) -> Self {
        let capacity = 1024;
        let usage = usage | wgpu::BufferUsages::COPY_DST;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity,
            usage,
            mapped_at_creation: false,
        });
        DynBuffer {
            buffer,
            capacity,
            usage,
            label,
        }
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let needed = (data.len() as u64).next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
        if needed > self.capacity {
            self.capacity = needed.next_power_of_two();
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: self.capacity,
                usage: self.usage,
                mapped_at_creation: false,
            });
        }
        let mut padded;
        let bytes = if (data.len() as u64).is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT) {
            data
        } else {
            padded = data.to_vec();
            padded.resize(needed as usize, 0);
            &padded[..]
        };
        queue.write_buffer(&self.buffer, 0, bytes);
    }
}

/// Renders the 3D view into an offscreen texture of any size.
pub struct Viewport {
    mesh_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: GpuTexture,
    textures: HashMap<Uuid, GpuTexture>,
    vertices: DynBuffer,
    indices: DynBuffer,
    lines: DynBuffer,
    overlay: DynBuffer,
    batches: Vec<Batch>,
    line_count: u32,
    overlay_count: u32,
    target: Option<Target>,
    generation: u64,
    pub background: [f64; 4],
}

#[allow(clippy::too_many_arguments)]
fn create_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
    rgba: &[u8],
    fingerprint: u64,
) -> GpuTexture {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture_with_data(
        queue,
        &wgpu::TextureDescriptor {
            label: Some("project texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        rgba,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("texture bind group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    GpuTexture {
        fingerprint,
        size: ImageSize { width, height },
        bind_group,
        _texture: texture,
    }
}

impl Viewport {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Viewport {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("viewport shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera"),
            contents: bytemuck::bytes_of(&CameraUniform {
                view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera bind group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // Pixel art: always nearest filtering, like Blockbench.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&texture_layout)],
            ..Default::default()
        });
        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("line pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout)],
            ..Default::default()
        });

        let multisample = wgpu::MultisampleState {
            count: SAMPLES,
            ..Default::default()
        };
        let blend_target = [Some(wgpu::ColorTargetState {
            format: COLOR_FORMAT,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let mesh_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4];
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh pipeline"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_mesh"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &mesh_attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_mesh"),
                compilation_options: Default::default(),
                targets: &blend_target,
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                // Blockbench renders cube faces double sided.
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample,
            multiview_mask: None,
            cache: None,
        });

        let line_attrs = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];
        let make_line_pipeline = |label: &str, depth_test: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&line_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_line"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<LineVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &line_attrs,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_line"),
                    compilation_options: Default::default(),
                    targets: &blend_target,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(if depth_test {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Always
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };
        let line_pipeline = make_line_pipeline("line pipeline", true);
        let overlay_pipeline = make_line_pipeline("overlay pipeline", false);

        let white = create_texture(device, queue, &texture_layout, &sampler, 1, 1, &[255; 4], 0);

        Viewport {
            mesh_pipeline,
            line_pipeline,
            overlay_pipeline,
            camera_buffer,
            camera_bind_group,
            texture_layout,
            sampler,
            white,
            textures: HashMap::new(),
            vertices: DynBuffer::new(device, "vertices", wgpu::BufferUsages::VERTEX),
            indices: DynBuffer::new(device, "indices", wgpu::BufferUsages::INDEX),
            lines: DynBuffer::new(device, "lines", wgpu::BufferUsages::VERTEX),
            overlay: DynBuffer::new(device, "overlay lines", wgpu::BufferUsages::VERTEX),
            batches: Vec::new(),
            line_count: 0,
            overlay_count: 0,
            target: None,
            generation: 0,
            // Blockbench's dark theme viewport background, sRGB-encoded.
            background: [0.161, 0.196, 0.247, 1.0],
        }
    }

    /// Uploads textures that are new or changed and drops removed ones.
    pub fn sync_textures(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        project: &Project,
        project_dir: Option<&Path>,
    ) {
        self.textures.retain(|u, _| project.texture(*u).is_some());
        for texture in &project.textures {
            let fp = fingerprint(texture);
            if self
                .textures
                .get(&texture.uuid)
                .is_some_and(|t| t.fingerprint == fp)
            {
                continue;
            }
            let gpu = match load_texture_image(texture, project_dir) {
                Some(img) => create_texture(
                    device,
                    queue,
                    &self.texture_layout,
                    &self.sampler,
                    img.width(),
                    img.height(),
                    img.as_raw(),
                    fp,
                ),
                // Missing image: Blockbench shows a magenta/black checker.
                None => {
                    let px = [
                        [255, 0, 220, 255],
                        [0, 0, 0, 255],
                        [0, 0, 0, 255],
                        [255, 0, 220, 255],
                    ]
                    .concat();
                    let mut g = create_texture(
                        device,
                        queue,
                        &self.texture_layout,
                        &self.sampler,
                        2,
                        2,
                        &px,
                        fp,
                    );
                    g.size = ImageSize {
                        width: 16,
                        height: 16,
                    };
                    g
                }
            };
            self.textures.insert(texture.uuid, gpu);
        }
    }

    /// Replaces a texture's pixels directly (live painting), without going
    /// through the project. The next [`Viewport::sync_textures`] after the
    /// project texture changes reloads it from the project as usual.
    pub fn update_texture_image(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uuid: Uuid,
        image: &image::RgbaImage,
    ) {
        let (w, h) = image.dimensions();
        let fingerprint = self.textures.get(&uuid).map_or(0, |t| t.fingerprint);
        let same_size = self
            .textures
            .get(&uuid)
            .is_some_and(|t| t.size.width == w && t.size.height == h);
        if same_size {
            let t = &self.textures[&uuid];
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &t._texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                image.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        } else {
            let gpu = create_texture(
                device,
                queue,
                &self.texture_layout,
                &self.sampler,
                w,
                h,
                image.as_raw(),
                fingerprint,
            );
            self.textures.insert(uuid, gpu);
        }
    }

    /// Pixel size of an uploaded texture.
    pub fn image_size(&self, uuid: Uuid) -> Option<ImageSize> {
        self.textures.get(&uuid).map(|t| t.size)
    }

    pub fn upload_scene(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &SceneMesh) {
        self.vertices
            .write(device, queue, bytemuck::cast_slice(&scene.vertices));
        self.indices
            .write(device, queue, bytemuck::cast_slice(&scene.indices));
        self.lines
            .write(device, queue, bytemuck::cast_slice(&scene.lines));
        self.overlay
            .write(device, queue, bytemuck::cast_slice(&scene.overlay_lines));
        self.batches = scene.batches.clone();
        self.line_count = scene.lines.len() as u32;
        self.overlay_count = scene.overlay_lines.len() as u32;
    }

    fn ensure_target(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let size = [size[0].clamp(1, 8192), size[1].clamp(1, 8192)];
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let make = |label, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let msaa = make(
            "viewport msaa",
            COLOR_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = make(
            "viewport depth",
            DEPTH_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let resolve = make(
            "viewport color",
            COLOR_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        self.target = Some(Target {
            size,
            msaa: view(&msaa),
            depth: view(&depth),
            resolve_view: view(&resolve),
            resolve,
        });
        self.generation += 1;
    }

    /// Changes whenever the output texture is recreated (e.g. on resize), so
    /// the UI knows to register the new view.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The rendered image (valid after [`Viewport::render`]).
    pub fn output_view(&self) -> Option<&wgpu::TextureView> {
        self.target.as_ref().map(|t| &t.resolve_view)
    }

    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        camera: &OrbitCamera,
    ) {
        self.ensure_target(device, size);
        let target = self.target.as_ref().expect("created above");
        let aspect = target.size[0] as f32 / target.size[1] as f32;
        queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::bytes_of(&CameraUniform {
                view_proj: camera.view_proj(aspect).to_cols_array_2d(),
            }),
        );

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viewport"),
        });
        {
            let [r, g, b, a] = self.background;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.msaa,
                    depth_slice: None,
                    resolve_target: Some(&target.resolve_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &self.camera_bind_group, &[]);

            if self.line_count > 0 {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, self.lines.buffer.slice(..));
                pass.draw(0..self.line_count, 0..1);
            }
            if !self.batches.is_empty() {
                pass.set_pipeline(&self.mesh_pipeline);
                pass.set_vertex_buffer(0, self.vertices.buffer.slice(..));
                pass.set_index_buffer(self.indices.buffer.slice(..), wgpu::IndexFormat::Uint32);
                for batch in &self.batches {
                    let bg = batch
                        .texture
                        .and_then(|u| self.textures.get(&u))
                        .map(|t| &t.bind_group)
                        .unwrap_or(&self.white.bind_group);
                    pass.set_bind_group(1, bg, &[]);
                    pass.draw_indexed(batch.indices.clone(), 0, 0..1);
                }
            }
            if self.overlay_count > 0 {
                pass.set_pipeline(&self.overlay_pipeline);
                pass.set_vertex_buffer(0, self.overlay.buffer.slice(..));
                pass.draw(0..self.overlay_count, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }

    /// Copies the rendered image back to the CPU (tests and screenshots).
    pub fn read_pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<image::RgbaImage> {
        let target = self.target.as_ref()?;
        let [w, h] = target.size;
        let bytes_per_row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (bytes_per_row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target.resolve,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut out = image::RgbaImage::new(w, h);
        for y in 0..h {
            let row = &data[(y * bytes_per_row) as usize..][..(w * 4) as usize];
            out.as_mut()[(y * w * 4) as usize..][..(w * 4) as usize].copy_from_slice(row);
        }
        Some(out)
    }
}
