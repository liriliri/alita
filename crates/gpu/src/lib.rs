//! The wgpu renderer: drawing a render plan onto the screen.
//!
//! L3. This crate takes the plan that alita-compose produces and draws it with
//! wgpu. It owns the pipelines and the shaders, and knows nothing about the
//! scene or about the UI.
//!
//! # How a frame is drawn
//!
//! The scene is rendered into an offscreen colour texture with its own depth
//! buffer, and the result is then shown as a picture. The desktop app uses
//! that: egui owns the device and the render pass, and the renderer hands it
//! a texture to draw. The headless CLI uses the same path and reads the
//! pixels back instead.
//!
//! Rendering offscreen rather than straight into egui's pass keeps the depth
//! buffer under our control: egui's own pass carries no depth attachment, so
//! a 3D scene drawn straight into it would have no way to hide the parts of
//! an object that are behind other objects.

use alita_compose::{Camera, MaterialParams, RenderPlan, Vertex};
use wgpu::util::DeviceExt;

/// The uniform buffer the shader reads.
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Globals {
    /// The view-projection matrix, as four column vectors.
    pub view_projection: [[f32; 4]; 4],
    /// The direction the key light comes from.
    pub light_direction: [f32; 3],
    /// The strength of the ambient light.
    pub ambient: f32,
}

/// The shader the scene is drawn with.
///
/// It is a simple lambert term, matching the reference shading in
/// alita-compose.
const SCENE_SHADER: &str = r#"
struct Globals {
    view_projection: mat4x4<f32>,
    light_direction: vec3<f32>,
    ambient: f32,
};

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

/// Turns a colour from linear light into gamma space.
fn linear_to_srgb(c: f32) -> f32 {
    let v = clamp(c, 0.0, 1.0);
    if v <= 0.0031308 {
        return v * 12.92;
    }
    return 1.055 * pow(v, 1.0 / 2.4) - 0.055;
}

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.position = globals.view_projection * vec4<f32>(input.position, 1.0);
    out.normal = input.normal;
    out.color = input.color;
    return out;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let normal = normalize(input.normal);
    let light = normalize(globals.light_direction);
    let diffuse = max(dot(normal, light), 0.0);
    let shade = globals.ambient + diffuse * 0.75;
    let lit = input.color.rgb * shade;
    return vec4<f32>(
        linear_to_srgb(lit.r),
        linear_to_srgb(lit.g),
        linear_to_srgb(lit.b),
        input.color.a,
    );
}
"#;

/// The shader the ground grid is drawn with.
///
/// The grid fades out with distance so the horizon does not turn into noise.
///
/// The greys it draws are already in gamma space, because they are the
/// colour of a line on the screen and not a lit surface.
const GRID_SHADER: &str = r#"
struct Globals {
    view_projection: mat4x4<f32>,
    light_direction: vec3<f32>,
    ambient: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) fade: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;

@vertex
fn vertex_main(
    @location(0) position: vec3<f32>,
    @location(1) fade: f32,
) -> VertexOutput {
    var out: VertexOutput;
    out.position = globals.view_projection * vec4<f32>(position, 1.0);
    out.fade = fade;
    return out;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let grey = mix(0.16, 0.30, input.fade);
    return vec4<f32>(grey, grey, grey * 1.15, 1.0);
}
"#;

/// The shader that puts the finished picture on the screen.
///
/// It draws one triangle that covers the whole target and samples the
/// offscreen texture.
const BLIT_SHADER: &str = r#"
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var scene_sampler: sampler;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    // One oversized triangle covers the target; no vertex buffer is needed.
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    var out: VertexOutput;
    let pos = positions[index];
    out.position = vec4<f32>(pos, 0.0, 1.0);
    // The texture is drawn with its origin at the top left.
    out.uv = vec2<f32>((pos.x + 1.0) * 0.5, (1.0 - pos.y) * 0.5);
    return out;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(scene, scene_sampler, input.uv);
}
"#;

/// A vertex of the ground grid.
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct GridVertex {
    /// The position in world space.
    pub position: [f32; 3],
    /// How bright the line is, from 0 to 1.
    pub fade: f32,
}

/// The renderer: the device, the pipelines and the resources they need.
pub struct Renderer {
    /// The device the renderer draws with.
    pub device: wgpu::Device,
    /// The queue the renderer submits to.
    pub queue: wgpu::Queue,
    /// The format of the colour target.
    pub format: wgpu::TextureFormat,
    /// The pipeline that draws meshes.
    pub scene_pipeline: wgpu::RenderPipeline,
    /// The pipeline that draws the grid.
    pub grid_pipeline: wgpu::RenderPipeline,
    /// The pipeline that puts the finished picture on the screen.
    pub blit_pipeline: wgpu::RenderPipeline,
    /// The layout the scene pipelines share.
    pub bind_group_layout: wgpu::BindGroupLayout,
    /// The layout the blit pipeline uses.
    pub blit_bind_group_layout: wgpu::BindGroupLayout,
    /// The buffer holding the globals.
    pub globals_buffer: wgpu::Buffer,
    /// The bind group that points at the globals.
    pub globals_bind_group: wgpu::BindGroup,
    /// The sampler the blit uses.
    pub sampler: wgpu::Sampler,
    /// The offscreen texture the scene is drawn into.
    pub color_texture: wgpu::Texture,
    /// The view onto the offscreen texture.
    pub color_view: wgpu::TextureView,
    /// The depth buffer for the offscreen target.
    pub depth_texture: wgpu::Texture,
    /// The view onto the depth buffer.
    pub depth_view: wgpu::TextureView,
    /// The bind group that samples the offscreen texture.
    pub blit_bind_group: wgpu::BindGroup,
    /// The size of the current targets.
    pub size: [u32; 2],
    /// The vertex buffers of the last drawn frame. They are kept until the
    /// next frame so the GPU is never reading a buffer that has been freed.
    frame_buffers: Vec<wgpu::Buffer>,
    /// The grid's vertex buffer.
    grid_buffer: Option<wgpu::Buffer>,
    /// How many vertices the grid buffer holds.
    grid_vertex_count: u32,
}

impl Renderer {
    /// Create a renderer with its own device.
    ///
    /// This is what the headless CLI uses to render an image without a window.
    pub fn new(width: u32, height: u32) -> Result<Self, RendererError> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = wgpu::Backends::PRIMARY;
        let instance = wgpu::Instance::new(descriptor);

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| RendererError::Adapter(e.to_string()))?;

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("alita device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::default(),
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .map_err(|e| RendererError::Device(e.to_string()))?;

        // The offscreen target is RGBA, so a readback gives the bytes in the
        // order an image file expects.
        // A plain unorm target, in gamma space: the shader turns its
        // linear light into gamma space itself, and the display reads the
        // bytes as gamma space. The window draws into the same kind of
        // target, so both paths give the same picture.
        let format = wgpu::TextureFormat::Rgba8Unorm;
        Ok(Self::with_device(device, queue, format, width, height))
    }

    /// Create a renderer on a device that already exists.
    ///
    /// The desktop app uses this: egui owns the device and the renderer draws
    /// into a texture that egui then shows.
    pub fn with_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Self {
        let scene_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alita scene shader"),
            source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
        });
        let grid_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alita grid shader"),
            source: wgpu::ShaderSource::Wgsl(GRID_SHADER.into()),
        });
        let blit_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alita blit shader"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("alita globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Globals>() as u64),
                },
                count: None,
            }],
        });

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alita globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita globals bind group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alita scene pipeline"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("alita scene layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32x3,
                        2 => Float32x4,
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alita grid pipeline"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("alita grid layout"),
                bind_group_layouts: &[Some(&bind_group_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &grid_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GridVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3,
                        1 => Float32,
                    ],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &grid_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let blit_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("alita blit layout"),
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

        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alita blit pipeline"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("alita blit pipeline layout"),
                bind_group_layouts: &[Some(&blit_bind_group_layout)],
                immediate_size: 0,
            })),
            vertex: wgpu::VertexState {
                module: &blit_shader,
                entry_point: Some("vertex_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &blit_shader,
                entry_point: Some("fragment_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("alita sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let (color_texture, color_view) = Self::create_color(&device, format, width, height);
        let (depth_texture, depth_view) = Self::create_depth(&device, width, height);
        let blit_bind_group = Self::create_blit_bind_group(
            &device,
            &blit_bind_group_layout,
            &color_view,
            &sampler,
        );

        Self {
            device,
            queue,
            format,
            scene_pipeline,
            grid_pipeline,
            blit_pipeline,
            bind_group_layout,
            blit_bind_group_layout,
            globals_buffer,
            globals_bind_group,
            sampler,
            color_texture,
            color_view,
            depth_texture,
            depth_view,
            blit_bind_group,
            size: [width.max(1), height.max(1)],
            frame_buffers: Vec::new(),
            grid_buffer: None,
            grid_vertex_count: 0,
        }
    }

    /// Create the offscreen colour target for a size.
    fn create_color(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita scene target"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        (texture, view)
    }

    /// Create the depth buffer for a size.
    fn create_depth(device: &wgpu::Device, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita depth"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        (texture, view)
    }

    /// Create the bind group that samples the offscreen texture.
    fn create_blit_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita blit bind group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Resize the targets, when the window changed size.
    pub fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.size == [width, height] {
            return;
        }
        let (color_texture, color_view) = Self::create_color(&self.device, self.format, width, height);
        let (depth_texture, depth_view) = Self::create_depth(&self.device, width, height);
        self.blit_bind_group = Self::create_blit_bind_group(
            &self.device,
            &self.blit_bind_group_layout,
            &color_view,
            &self.sampler,
        );
        self.color_texture = color_texture;
        self.color_view = color_view;
        self.depth_texture = depth_texture;
        self.depth_view = depth_view;
        self.size = [width, height];
    }

    /// The globals the shader needs for a frame.
    pub fn globals_for(&self, camera: &Camera, aspect: f32) -> Globals {
        Globals {
            view_projection: camera.view_projection(aspect).to_cols_array_2d(),
            light_direction: [-0.4, 0.8, 0.45],
            ambient: 0.25,
        }
    }

    /// Draw a plan into the offscreen target.
    ///
    /// The plan's viewport decides the size of the target, so the target is
    /// resized when it does not match. The finished picture is in
    /// [Renderer::color_view].
    pub fn prepare_frame(&mut self, plan: &RenderPlan) {
        let width = plan.viewport[0].max(1);
        let height = plan.viewport[1].max(1);
        self.resize(width, height);

        let aspect = width as f32 / height as f32;
        let globals = self.globals_for(&plan.camera, aspect);
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // Upload the geometry. The buffers are kept until the next frame so
        // the GPU is never reading a buffer that has been freed.
        self.frame_buffers.clear();
        let mut draws: Vec<(wgpu::Buffer, u32)> = Vec::new();
        for item in &plan.items {
            if item.vertices.is_empty() || item.indices.is_empty() {
                continue;
            }
            let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("alita vertices"),
                contents: bytemuck::cast_slice(&item.vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            self.frame_buffers.push(buffer.clone());
            draws.push((buffer, item.indices.len() as u32));
        }

        self.update_grid();

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("alita encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("alita scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: plan.background[0] as f64,
                            g: plan.background[1] as f64,
                            b: plan.background[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            pass.set_bind_group(0, &self.globals_bind_group, &[]);

            // The grid goes first, so the objects sit on top of it.
            if self.grid_vertex_count > 0
                && let Some(buffer) = &self.grid_buffer
            {
                pass.set_pipeline(&self.grid_pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..self.grid_vertex_count, 0..1);
            }

            pass.set_pipeline(&self.scene_pipeline);
            for (buffer, count) in &draws {
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }

        self.queue.submit(Some(encoder.finish()));
    }

    /// Show the finished picture in a render pass.
    ///
    /// This is the step that puts the scene on the screen: the offscreen
    /// texture is drawn over the whole target.
    pub fn blit(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.blit_pipeline);
        pass.set_bind_group(0, &self.blit_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Render a plan and read the pixels back as RGBA bytes.
    ///
    /// This is the headless path: the CLI uses it to render a scene to a PNG.
    pub fn render_to_rgba(&mut self, plan: &RenderPlan) -> Result<Vec<u8>, RendererError> {
        let width = plan.viewport[0].max(1);
        let height = plan.viewport[1].max(1);

        self.prepare_frame(plan);

        // A separate target that can be copied back.
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita readback target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        // Draw the offscreen picture into the copyable target.
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("alita readback encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("alita readback pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.blit(&mut pass);
        }
        self.queue.submit(Some(encoder.finish()));

        // Read the frame back. The rows of a texture are padded to a multiple
        // of 256 bytes, so the padding is dropped afterwards.
        let padded_width = width.div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alita readback buffer"),
            size: (padded_width * height * 4) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("alita copy encoder"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_width * 4),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .map_err(|e| RendererError::Device(e.to_string()))?;
        rx.recv()
            .map_err(|e| RendererError::Device(e.to_string()))?
            .map_err(|e| RendererError::Device(e.to_string()))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|e| RendererError::Device(e.to_string()))?;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in 0..height {
            let start = (row * padded_width * 4) as usize;
            let end = start + (width * 4) as usize;
            pixels.extend_from_slice(&mapped[start..end]);
        }
        drop(mapped);
        buffer.unmap();

        Ok(pixels)
    }

    /// Rebuild the grid's vertex buffer.
    fn update_grid(&mut self) {
        let extent = 20.0;
        let lines = alita_compose::ground_grid(extent, 20);
        let mut vertices = Vec::with_capacity(lines.len() * 2);
        for line in &lines {
            // The grid fades out towards its edges.
            let fade =
                1.0 - (line.from.x.abs().max(line.from.z.abs()) / extent).clamp(0.0, 1.0);
            vertices.push(GridVertex {
                position: line.from.to_array(),
                fade,
            });
            vertices.push(GridVertex {
                position: line.to.to_array(),
                fade,
            });
        }
        if vertices.is_empty() {
            self.grid_buffer = None;
            self.grid_vertex_count = 0;
            return;
        }
        self.grid_vertex_count = vertices.len() as u32;
        self.grid_buffer = Some(self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("alita grid"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }));
    }
}

/// Why the renderer could not start.
#[derive(Debug)]
pub enum RendererError {
    /// No GPU adapter could be found.
    Adapter(String),
    /// The GPU device could not be created, or the device was lost.
    Device(String),
}

impl std::fmt::Display for RendererError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RendererError::Adapter(m) => write!(f, "no suitable GPU adapter: {m}"),
            RendererError::Device(m) => write!(f, "could not create a GPU device: {m}"),
        }
    }
}

impl std::error::Error for RendererError {}

/// The colour a material shows as, for the CPU-side reference.
pub fn reference_shade(material: &MaterialParams, normal: alita_geom::Vec3) -> [f32; 4] {
    alita_compose::shade(material, normal, alita_geom::Vec3::new(-0.4, 0.8, 0.45))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_globals_hold_the_camera_matrix() {
        let camera = Camera::default();
        let globals = Globals {
            view_projection: camera.view_projection(1.5).to_cols_array_2d(),
            light_direction: [0.0, 1.0, 0.0],
            ambient: 0.25,
        };
        // The matrix is not the identity, so the camera is really in there.
        assert_ne!(globals.view_projection[3][3], 1.0);
    }

    #[test]
    fn the_shaders_have_the_expected_entries() {
        assert!(SCENE_SHADER.contains("vertex_main"));
        assert!(SCENE_SHADER.contains("fragment_main"));
        assert!(GRID_SHADER.contains("vertex_main"));
        assert!(BLIT_SHADER.contains("fragment_main"));
    }
}
