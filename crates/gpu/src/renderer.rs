//! The renderer: the device it draws with, and the resources it needs.
//!
//! The renderer owns the device, the queue and the pipelines, and it is the
//! one that builds them. The desktop app hands it a device that egui owns,
//! and the command line asks it for a device of its own.

use alita_geom::Mat4;

use crate::pipeline;
use crate::shader::{Globals, Shaders, Uniforms};
use crate::target;
use crate::texture::{self, TextureEntry};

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
    /// The pipeline that draws the canvas lines.
    pub canvas_line_pipeline: wgpu::RenderPipeline,
    /// The pipeline that draws the lines of the gizmo pass.
    ///
    /// They are drawn over everything else, so they are not tested against
    /// the depth of the scene.
    pub canvas_gizmo_pipeline: wgpu::RenderPipeline,
    /// The pipeline that draws the canvas triangles.
    pub canvas_triangle_pipeline: wgpu::RenderPipeline,
    /// The pipeline that draws the triangles of the gizmo pass.
    pub canvas_gizmo_triangle_pipeline: wgpu::RenderPipeline,
    /// The pipeline that puts the finished picture on the screen.
    pub blit_pipeline: wgpu::RenderPipeline,
    /// The layout the scene pipelines share.
    pub bind_group_layout: wgpu::BindGroupLayout,
    /// The layout the pictures of the materials use.
    pub texture_bind_group_layout: wgpu::BindGroupLayout,
    /// The bind group that holds a white picture, for the materials that
    /// have none.
    pub white_bind_group: wgpu::BindGroup,
    /// The bind group that holds a white picture of numbers, for the
    /// materials that have no picture of the roughness and the metallicness.
    pub numbers_bind_group: wgpu::BindGroup,
    /// The bind group that holds a flat normal, for the materials that have
    /// no picture of the normal.
    pub flat_normal_bind_group: wgpu::BindGroup,
    /// The layout the blit pipeline uses.
    pub blit_bind_group_layout: wgpu::BindGroupLayout,
    /// The buffer holding the globals.
    pub globals_buffer: wgpu::Buffer,
    /// The bind group that points at the globals.
    pub globals_bind_group: wgpu::BindGroup,
    /// The sampler the blit uses.
    pub sampler: wgpu::Sampler,
    /// The offscreen texture the scene is drawn into.
    ///
    /// It holds the samples of the picture: it is what the scene is drawn
    /// into, and the samples are resolved into [Renderer::color_texture].
    pub sample_texture: wgpu::Texture,
    /// The view onto the offscreen texture the samples are drawn into.
    pub sample_view: wgpu::TextureView,
    /// The texture the finished picture is in.
    pub color_texture: wgpu::Texture,
    /// The view onto the finished picture.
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
    pub(crate) frame_buffers: Vec<wgpu::Buffer>,
    /// The pictures that have been given to the GPU. The same picture is
    /// only given once, however many frames it is in.
    pub(crate) textures: Vec<TextureEntry>,
    /// The vertex buffers of the geometry of the plan.
    ///
    /// They are kept while the plan holds the same geometry, so that
    /// turning the camera does not send the model to the card all over
    /// again.
    pub(crate) item_buffers: Vec<wgpu::Buffer>,
    /// The generation the buffers were filled for.
    pub(crate) generation: Option<u64>,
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
        let shaders = Shaders::new(&device);
        let uniforms = Uniforms::new(&device);
        let texture_layout = texture::layout(&device);

        let scene_pipeline = pipeline::create_scene_pipeline(
            &device,
            format,
            &uniforms.layout,
            &texture_layout,
            &shaders.scene,
        );

        // The canvas is drawn over the scene. It never writes to the depth
        // buffer: it is tested against the depth of the scene, so the things
        // in front hide it, and the things it draws never hide anything.
        let canvas_layout = pipeline::layout(&device, &uniforms.layout, &texture_layout);
        let canvas_line_pipeline =
            pipeline::create_line_pipeline(&device, &canvas_layout, &shaders.line, format, false);
        let canvas_gizmo_pipeline =
            pipeline::create_line_pipeline(&device, &canvas_layout, &shaders.line, format, true);
        let canvas_triangle_pipeline =
            pipeline::create_triangle_pipeline(&device, &canvas_layout, &shaders.canvas, format, false);
        let canvas_gizmo_triangle_pipeline =
            pipeline::create_triangle_pipeline(&device, &canvas_layout, &shaders.canvas, format, true);

        let blit_bind_group_layout = pipeline::blit_layout(&device);
        let blit_pipeline =
            pipeline::create_blit_pipeline(&device, format, &blit_bind_group_layout, &shaders.blit);

        // A material without a picture is drawn with a stand-in: a white one
        // for the colour, a white one of numbers for the roughness and the
        // metallicness, and a flat one for the normal.
        let white_bind_group = texture::white(&device, &queue, &texture_layout);
        let numbers_bind_group = texture::numbers(&device, &queue, &texture_layout);
        let flat_normal_bind_group = texture::flat_normal(&device, &queue, &texture_layout);

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("alita sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let (sample_texture, sample_view, color_texture, color_view) =
            target::create_color(&device, format, width, height);
        let (depth_texture, depth_view) = target::create_depth(&device, width, height);
        let blit_bind_group =
            target::create_blit_bind_group(&device, &blit_bind_group_layout, &color_view, &sampler);

        Self {
            device,
            queue,
            format,
            scene_pipeline,
            canvas_line_pipeline,
            canvas_gizmo_pipeline,
            canvas_triangle_pipeline,
            canvas_gizmo_triangle_pipeline,
            blit_pipeline,
            bind_group_layout: uniforms.layout,
            texture_bind_group_layout: texture_layout,
            white_bind_group,
            numbers_bind_group,
            flat_normal_bind_group,
            blit_bind_group_layout,
            globals_buffer: uniforms.buffer,
            globals_bind_group: uniforms.bind_group,
            sampler,
            sample_texture,
            sample_view,
            color_texture,
            color_view,
            depth_texture,
            depth_view,
            blit_bind_group,
            size: [width.max(1), height.max(1)],
            frame_buffers: Vec::new(),
            textures: Vec::new(),
            item_buffers: Vec::new(),
            generation: None,
        }
    }

    /// The globals the shader needs for a frame.
    pub fn globals_for(&self, view_projection: &Mat4) -> Globals {
        Globals {
            view_projection: view_projection.to_cols_array_2d(),
            light_direction: [-0.4, 0.8, 0.45],
            ambient: 0.25,
        }
    }
}
