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

use std::sync::Arc;

use alita_compose::{
    CanvasLine, CanvasPlan, CanvasVertex, MaterialParams, MaterialTextures, Pass, PictureKind,
    PlanTexture, RenderPlan, Vertex,
};
use alita_geom::Mat4;
use alita_scene::{DecodedImage, Filter, Wrap};
use wgpu::util::DeviceExt;

mod band;

use band::{Band, band_of};

/// How many samples each pixel of the picture holds.
///
/// The picture is drawn with more than one sample per pixel and the
/// samples are resolved into the picture that is shown, so that the edges
/// of the things in it are smooth. This is what the viewport of Blender
/// does, and it is the difference between a picture and a staircase.
const SAMPLES: u32 = 4;

/// How many corners a band of a line has.
///
/// The band is drawn as two triangles: the two ends of the line, each of
/// them on either side of it.
const BAND_CORNERS: u32 = 6;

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
    @location(3) uv: vec2<f32>,
    @location(4) roughness: f32,
    @location(5) metallic: f32,
    @location(6) normal_scale: f32,
    @location(7) tangent: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) roughness: f32,
    @location(4) metallic: f32,
    @location(5) tangent: vec4<f32>,
    @location(6) normal_scale: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;

// The picture of the colour, and the sampler that says how it is read.
@group(1) @binding(0) var base_color_texture: texture_2d<f32>;
@group(1) @binding(1) var base_color_sampler: sampler;

// The picture of the roughness and the metallicness. It holds numbers, so
// it is read as it is.
@group(2) @binding(0) var metallic_roughness_texture: texture_2d<f32>;
@group(2) @binding(1) var metallic_roughness_sampler: sampler;

// The picture of the normal of the surface. It holds numbers as well.
@group(3) @binding(0) var normal_texture: texture_2d<f32>;
@group(3) @binding(1) var normal_sampler: sampler;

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
    out.uv = input.uv;
    out.roughness = input.roughness;
    out.metallic = input.metallic;
    out.tangent = input.tangent;
    out.normal_scale = input.normal_scale;
    return out;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // The picture of the normal says which way the surface faces at every
    // point of it. It is in the frame of the surface, so the tangent and
    // the bitangent say how to turn it into the frame of the world.
    let picture_normal = textureSample(normal_texture, normal_sampler, input.uv).xyz * 2.0 - 1.0;
    let tangent = normalize(input.tangent.xyz);
    let bitangent = normalize(cross(input.normal, tangent) * input.tangent.w);
    let normal = normalize(
        tangent * picture_normal.x * input.normal_scale
        + bitangent * picture_normal.y * input.normal_scale
        + input.normal * picture_normal.z
    );

    let light = normalize(globals.light_direction);
    let diffuse = max(dot(normal, light), 0.0);

    // The picture of the colour is multiplied into the colour of the
    // surface, the way the format says it is. A material without a picture
    // is drawn with a white one, so it keeps its own colour.
    let picture = textureSample(base_color_texture, base_color_sampler, input.uv).rgb;
    let numbers = textureSample(metallic_roughness_texture, metallic_roughness_sampler, input.uv);

    // The format packs the roughness, the metallicness and the occlusion
    // into one picture: the green channel is the roughness, the blue channel
    // is the metallicness and the red channel is the occlusion.
    let roughness = clamp(input.roughness * numbers.g, 0.0, 1.0);
    let metallic = clamp(input.metallic * numbers.b, 0.0, 1.0);
    let occlusion = numbers.r;

    let base = input.color.rgb * picture;

    // The shading the reference on the CPU does.
    let ambient = globals.ambient * occlusion;
    let specular_power = mix(64.0, 4.0, roughness);
    let specular = pow(diffuse, specular_power) * (1.0 - roughness);
    let lit = base * (ambient + diffuse * 0.75) + vec3<f32>(specular * 0.3);
    // A metal surface takes its colour from the light rather than the base.
    let metal_tint = metallic * base;
    let colour = lit * (1.0 - metallic) + metal_tint * diffuse;

    return vec4<f32>(
        linear_to_srgb(colour.r),
        linear_to_srgb(colour.g),
        linear_to_srgb(colour.b),
        input.color.a,
    );
}
"#;

/// The shader the canvas is drawn with.
///
/// The canvas draws lines and marks rather than lit surfaces, so each vertex
/// carries its own colour and the shader does nothing with it. The colours
/// arrive in gamma space, because they are the colour of a line on the
/// screen and not of a lit surface.
const CANVAS_SHADER: &str = r#"
struct Globals {
    view_projection: mat4x4<f32>,
    light_direction: vec3<f32>,
    ambient: f32,
};

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

@vertex
fn vertex_main(input: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    out.position = globals.view_projection * vec4<f32>(input.position, 1.0);
    out.color = input.color;
    return out;
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return input.color;
}
"#;

/// The shader the canvas lines are drawn with.
///
/// A line is a band of a fixed number of pixels, and the corners of the
/// band are worked out on the computer, where the camera is. So the shader
/// only has to say which corner of the band a vertex is, and how soft the
/// edge of the line is.
///
/// The two ends of the line are carried from the vertex stage as they are,
/// without being blended between the corners of the band, because they are
/// the same for the whole line and the softness of its edge is worked out
/// from them.
const CANVAS_LINE_SHADER: &str = r#"
struct BandInput {
    @location(0) a: vec4<f32>,
    @location(1) b: vec4<f32>,
    @location(2) c: vec4<f32>,
    @location(3) d: vec4<f32>,
    @location(4) start: vec2<f32>,
    @location(5) end: vec2<f32>,
    @location(6) color: vec4<f32>,
    @location(7) half_width: f32,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) start: vec2<f32>,
    @location(1) @interpolate(flat) end: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) half_width: f32,
};

@vertex
fn vertex_main(@builtin(vertex_index) index: u32, input: BandInput) -> VertexOutput {
    var out: VertexOutput;
    // The corners of the band, in the order they are drawn in: the two
    // ends of the line, each of them on either side of it, so that the
    // band is two triangles.
    var corners = array<vec4<f32>, 6>(
        input.a, input.b, input.c,
        input.c, input.b, input.d,
    );
    out.position = corners[index];
    out.start = input.start;
    out.end = input.end;
    out.color = input.color;
    out.half_width = input.half_width;
    return out;
}

/// How far a point is from a line, in pixels.
fn distance_to_line(point: vec2<f32>, start: vec2<f32>, end: vec2<f32>) -> f32 {
    let along = end - start;
    let length_squared = dot(along, along);
    var t = 0.0;
    if (length_squared > 0.0) {
        t = clamp(dot(point - start, along) / length_squared, 0.0, 1.0);
    }
    return distance(point, start + along * t);
}

@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    // The edge of a line is soft, so that it looks like a line and not
    // like a row of stairs.
    let half = max(input.half_width, 0.01);
    let fade = min(1.0, half * 0.5);
    let away = distance_to_line(input.position.xy, input.start, input.end);
    let alpha = 1.0 - smoothstep(half - fade, half, away);
    return vec4<f32>(input.color.rgb, input.color.a * alpha);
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
    frame_buffers: Vec<wgpu::Buffer>,
    /// The pictures that have been given to the GPU. The same picture is
    /// only given once, however many frames it is in.
    textures: Vec<TextureEntry>,
    /// The vertex buffers of the geometry of the plan.
    ///
    /// They are kept while the plan holds the same geometry, so that
    /// turning the camera does not send the model to the card all over
    /// again.
    item_buffers: Vec<wgpu::Buffer>,
    /// The generation the buffers were filled for.
    generation: Option<u64>,
}

/// A picture that has been given to the GPU.
struct TextureEntry {
    /// The size of the picture and the way it is sampled, so that the same
    /// picture with another sampler is given again.
    key: TextureKey,
    /// The picture itself, kept so that it stays in memory as long as the
    /// texture does, and so that the same picture is recognised.
    image: Arc<DecodedImage>,
    /// The bind group that hands the picture to the shader. It keeps the
    /// texture on the GPU alive.
    bind_group: wgpu::BindGroup,
}

/// What a picture is, so that the same one is not given to the GPU twice.
#[derive(Clone, Copy, PartialEq, Eq)]
struct TextureKey {
    width: u32,
    height: u32,
    kind: PictureKind,
    wrap_s: Wrap,
    wrap_t: Wrap,
    mag: Filter,
    min: Filter,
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
        let canvas_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alita canvas shader"),
            source: wgpu::ShaderSource::Wgsl(CANVAS_SHADER.into()),
        });
        let line_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("alita canvas line shader"),
            source: wgpu::ShaderSource::Wgsl(CANVAS_LINE_SHADER.into()),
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

        // The picture of a material, and the sampler that says how it is read.
        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("alita texture layout"),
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

        // A material without a picture is drawn with a white one, so that it
        // keeps the colour it has.
        let white_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita white texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &white_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let white_view = white_texture.create_view(&Default::default());
        let white_sampler = device.create_sampler(&Default::default());
        let white_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita white bind group"),
            layout: &texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&white_sampler),
                },
            ],
        });

        // A material without a picture of the roughness and the metallicness
        // is drawn with a white one. A white picture holds a roughness of
        // one, a metallicness of one and no occlusion, so the numbers of
        // the material are left as they are.
        let numbers_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita white numbers texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &numbers_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let numbers_view = numbers_texture.create_view(&Default::default());
        let numbers_sampler = device.create_sampler(&Default::default());
        let numbers_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita white numbers bind group"),
            layout: &texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&numbers_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&numbers_sampler),
                },
            ],
        });

        // A material without a picture of the normal is drawn with a flat
        // one, which says that the surface faces straight out of itself.
        let flat_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita flat normal texture"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &flat_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[128u8, 128, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let flat_view = flat_texture.create_view(&Default::default());
        let flat_sampler = device.create_sampler(&Default::default());
        let flat_normal_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita flat normal bind group"),
            layout: &texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&flat_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&flat_sampler),
                },
            ],
        });

        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("alita scene pipeline"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("alita scene layout"),
                bind_group_layouts: &[
                    Some(&bind_group_layout),
                    Some(&texture_bind_group_layout),
                    Some(&texture_bind_group_layout),
                    Some(&texture_bind_group_layout),
                ],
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
                        3 => Float32x2,
                        4 => Float32,
                        5 => Float32,
                        6 => Float32,
                        7 => Float32x4,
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
            multisample: multisample_state(),
            multiview_mask: None,
            cache: None,
        });

        // The canvas is drawn over the scene. It never writes to the depth
        // buffer: it is tested against the depth of the scene, so the things
        // in front hide it, and the things it draws never hide anything.
        // The layout the canvas pipelines share.
        let canvas_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("alita canvas layout"),
            bind_group_layouts: &[
                Some(&bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        // The lines of the canvas are drawn as bands: each line is a
        // rectangle of a fixed number of pixels, with soft edges. The
        // corners of the band are worked out on the computer, so every
        // line is one instance of the same shape.
        let canvas_line_pipeline =
            create_line_pipeline(&device, &canvas_layout, &line_shader, format, false);
        let canvas_gizmo_pipeline =
            create_line_pipeline(&device, &canvas_layout, &line_shader, format, true);

        let canvas_triangle_pipeline =
            create_triangle_pipeline(&device, &canvas_layout, &canvas_shader, format, false);
        let canvas_gizmo_triangle_pipeline =
            create_triangle_pipeline(&device, &canvas_layout, &canvas_shader, format, true);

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

        let (sample_texture, sample_view, color_texture, color_view) =
            Self::create_color(&device, format, width, height);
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
            canvas_line_pipeline,
            canvas_gizmo_pipeline,
            canvas_triangle_pipeline,
            canvas_gizmo_triangle_pipeline,
            blit_pipeline,
            bind_group_layout,
            texture_bind_group_layout,
            white_bind_group,
            numbers_bind_group,
            flat_normal_bind_group,
            blit_bind_group_layout,
            globals_buffer,
            globals_bind_group,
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

    /// Create the offscreen colour targets for a size.
    ///
    /// The first is the one the scene is drawn into: it holds the samples
    /// of every pixel. The second is the one the samples are resolved
    /// into, and it is the picture that is shown.
    fn create_color(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, wgpu::Texture, wgpu::TextureView) {
        let size = wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita scene target"),
            size,
            mip_level_count: 1,
            sample_count: SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());

        let resolved = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita scene picture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let resolved_view = resolved.create_view(&Default::default());
        (texture, view, resolved, resolved_view)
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
            sample_count: SAMPLES,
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
        let (sample_texture, sample_view, color_texture, color_view) =
            Self::create_color(&self.device, self.format, width, height);
        let (depth_texture, depth_view) = Self::create_depth(&self.device, width, height);
        self.blit_bind_group = Self::create_blit_bind_group(
            &self.device,
            &self.blit_bind_group_layout,
            &color_view,
            &self.sampler,
        );
        self.sample_texture = sample_texture;
        self.sample_view = sample_view;
        self.color_texture = color_texture;
        self.color_view = color_view;
        self.depth_texture = depth_texture;
        self.depth_view = depth_view;
        self.size = [width, height];
    }

    /// The globals the shader needs for a frame.
    pub fn globals_for(&self, view_projection: &Mat4) -> Globals {
        Globals {
            view_projection: view_projection.to_cols_array_2d(),
            light_direction: [-0.4, 0.8, 0.45],
            ambient: 0.25,
        }
    }

    /// Draw a plan and a canvas into the offscreen target.
    ///
    /// The plan's viewport decides the size of the target, so the target is
    /// resized when it does not match. The scene is drawn first and the
    /// canvas over it, so the canvas is tested against the depth of the
    /// scene: the parts of an object that stand in front hide the grid.
    /// The finished picture is in [Renderer::color_view].
    pub fn prepare_frame(&mut self, plan: &RenderPlan, canvas: &CanvasPlan) {
        let width = plan.viewport[0].max(1);
        let height = plan.viewport[1].max(1);
        self.resize(width, height);

        let aspect = width as f32 / height as f32;
        // The picture is drawn with this matrix, and the lines of the
        // canvas are put through it as well, so that they sit on it.
        let view_projection = plan.camera.view_projection(aspect);
        let globals = self.globals_for(&view_projection);
        self.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // The lines are drawn as bands: each one is a rectangle of a fixed
        // number of pixels, with soft edges. The camera and the viewport
        // say where a line is and how wide it is there.
        let viewport = [width as f32, height as f32];
        let near = plan.camera.near;
        let bands_of = |lines: &[CanvasLine]| -> Vec<Band> {
            lines
                .iter()
                .filter_map(|line| band_of(line, &view_projection, viewport, near))
                .collect()
        };

        // The pictures of the materials are given to the GPU. The ones
        // that were given last time are used again when they are the same.
        let groups = self.upload_textures(&plan.textures);

        // The buffers of the last frame are kept until this one is drawn,
        // so that the GPU is never reading a buffer that has been freed.
        self.frame_buffers.clear();

        // The geometry is sent to the card again only when it has changed.
        // The bands of the wire are made from the camera, so they are made
        // again every frame.
        let same = self.generation == Some(plan.generation);
        if !same {
            // The old buffers are kept for this frame, so that the GPU is
            // never reading a buffer that has been freed.
            self.frame_buffers.append(&mut self.item_buffers);
            self.generation = Some(plan.generation);
        }

        let mut draws: Vec<(wgpu::Buffer, u32, MaterialTextures)> = Vec::new();
        let mut wires: Vec<(wgpu::Buffer, u32)> = Vec::new();
        let mut filled = 0usize;
        for item in &plan.items {
            if !item.vertices.is_empty() && !item.indices.is_empty() {
                let buffer = match self.item_buffers.get(filled) {
                    Some(buffer) => buffer.clone(),
                    None => {
                        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("alita vertices"),
                            contents: bytemuck::cast_slice(&item.vertices),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                        self.item_buffers.push(buffer.clone());
                        buffer
                    }
                };
                filled += 1;
                draws.push((buffer, item.indices.len() as u32, item.textures));
            }
            // The wireframe is the edges of the mesh, and they are drawn
            // where the surfaces would be.
            if !item.edges.is_empty() {
                let bands = bands_of(&item.edges);
                if bands.is_empty() {
                    continue;
                }
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("alita wireframe"),
                    contents: bytemuck::cast_slice(&bands),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                self.frame_buffers.push(buffer.clone());
                wires.push((buffer, bands.len() as u32));
            }
        }

        // The canvas is uploaded pass by pass, because each pass has its
        // own place in the drawing order.
        let mut canvas_lines: Vec<(bool, wgpu::Buffer, u32)> = Vec::new();
        let mut canvas_triangles: Vec<(bool, wgpu::Buffer, u32)> = Vec::new();
        for pass in Pass::ALL {
            let geometry = canvas.pass(pass);
            // The gizmo pass is drawn over everything else, so what it draws
            // is not tested against the depth of the scene.
            let over_everything = pass == Pass::Gizmo;
            let bands = bands_of(&geometry.lines);
            if !bands.is_empty() {
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("alita canvas lines"),
                    contents: bytemuck::cast_slice(&bands),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                self.frame_buffers.push(buffer.clone());
                canvas_lines.push((over_everything, buffer, bands.len() as u32));
            }
            if !geometry.triangles.is_empty() {
                let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("alita canvas"),
                    contents: bytemuck::cast_slice(&geometry.triangles),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                self.frame_buffers.push(buffer.clone());
                canvas_triangles.push((over_everything, buffer, geometry.triangles.len() as u32));
            }
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("alita encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("alita scene pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    // The scene is drawn into the samples, and the samples
                    // are resolved into the picture that is shown.
                    view: &self.sample_view,
                    depth_slice: None,
                    resolve_target: Some(&self.color_view),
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

            // The scene goes first, so that the canvas is drawn over it.
            pass.set_pipeline(&self.scene_pipeline);
            for (buffer, count, textures) in &draws {
                // The pictures of the material are bound before the thing
                // that uses them is drawn.
                match textures.base_color.and_then(|index| groups.get(index)) {
                    Some(group) => pass.set_bind_group(1, group, &[]),
                    None => pass.set_bind_group(1, &self.white_bind_group, &[]),
                }
                match textures
                    .metallic_roughness
                    .and_then(|index| groups.get(index))
                {
                    Some(group) => pass.set_bind_group(2, group, &[]),
                    None => pass.set_bind_group(2, &self.numbers_bind_group, &[]),
                }
                match textures.normal.and_then(|index| groups.get(index)) {
                    Some(group) => pass.set_bind_group(3, group, &[]),
                    None => pass.set_bind_group(3, &self.flat_normal_bind_group, &[]),
                }
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }

            // The wireframe is drawn where the surfaces would be. Its lines
            // carry their own colour and read no picture, so the white one
            // is bound.
            if !wires.is_empty() {
                pass.set_bind_group(1, &self.white_bind_group, &[]);
                pass.set_bind_group(2, &self.numbers_bind_group, &[]);
                pass.set_bind_group(3, &self.flat_normal_bind_group, &[]);
                pass.set_pipeline(&self.canvas_line_pipeline);
                for (buffer, count) in &wires {
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..BAND_CORNERS, 0..*count);
                }
            }

            // The canvas goes over the scene, in the order of its passes. It
            // draws no picture, so the white one is bound.
            pass.set_bind_group(1, &self.white_bind_group, &[]);
            pass.set_bind_group(2, &self.numbers_bind_group, &[]);
            pass.set_bind_group(3, &self.flat_normal_bind_group, &[]);
            for (over_everything, buffer, count) in &canvas_lines {
                let pipeline = if *over_everything {
                    &self.canvas_gizmo_pipeline
                } else {
                    &self.canvas_line_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..BAND_CORNERS, 0..*count);
            }
            for (over_everything, buffer, count) in &canvas_triangles {
                let pipeline = if *over_everything {
                    &self.canvas_gizmo_triangle_pipeline
                } else {
                    &self.canvas_triangle_pipeline
                };
                pass.set_pipeline(pipeline);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }

        self.queue.submit(Some(encoder.finish()));
    }

    /// Give the pictures of the plan to the GPU.
    ///
    /// The same picture is only given once: the ones that were given last
    /// time are used again when they are the same. A picture that is no
    /// longer in the plan is let go.
    fn upload_textures(&mut self, textures: &[PlanTexture]) -> Vec<wgpu::BindGroup> {
        let mut previous = std::mem::take(&mut self.textures);
        let mut kept: Vec<TextureEntry> = Vec::with_capacity(textures.len());
        let mut groups = Vec::with_capacity(textures.len());
        for picture in textures {
            let key = TextureKey {
                width: picture.image.width,
                height: picture.image.height,
                kind: picture.kind,
                wrap_s: picture.sampler.wrap_s,
                wrap_t: picture.sampler.wrap_t,
                mag: picture.sampler.mag_filter,
                min: picture.sampler.min_filter,
            };
            // The same picture is recognised by where it is in memory, and
            // the key says what it holds and how it is to be sampled.
            let entry = match previous
                .iter()
                .position(|t| Arc::ptr_eq(&t.image, &picture.image) && t.key == key)
            {
                Some(index) => previous.remove(index),
                None => self.create_texture(picture, key),
            };
            groups.push(entry.bind_group.clone());
            kept.push(entry);
        }
        self.textures = kept;
        groups
    }

    /// Give one picture to the GPU.
    fn create_texture(&mut self, picture: &PlanTexture, key: TextureKey) -> TextureEntry {
        let width = picture.image.width.max(1);
        let height = picture.image.height.max(1);
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("alita texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // A colour picture is gamma encoded, and the GPU turns it into
            // light as it is read, so the shading is done in linear light. A
            // picture of numbers is read as it is.
            format: match picture.kind {
                PictureKind::Colour => wgpu::TextureFormat::Rgba8UnormSrgb,
                PictureKind::Numbers => wgpu::TextureFormat::Rgba8Unorm,
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.upload_pixels(&texture, size, &picture.image.pixels, width, height);

        let view = texture.create_view(&Default::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: address_mode(picture.sampler.wrap_s),
            address_mode_v: address_mode(picture.sampler.wrap_t),
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: filter_mode(picture.sampler.mag_filter),
            min_filter: filter_mode(picture.sampler.min_filter),
            ..Default::default()
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita texture bind group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        TextureEntry {
            key,
            image: picture.image.clone(),
            bind_group,
        }
    }

    /// Put the pixels of a picture onto the GPU.
    ///
    /// The rows are padded to the size the GPU likes, and the padding is
    /// never read.
    fn upload_pixels(
        &self,
        texture: &wgpu::Texture,
        size: wgpu::Extent3d,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) {
        let row = 4 * width as usize;
        let stride = row.div_ceil(256) * 256;
        let mut data = Vec::with_capacity(stride * height as usize);
        for line in 0..height as usize {
            let start = line * row;
            match pixels.get(start..start + row) {
                Some(bytes) => data.extend_from_slice(bytes),
                None => data.resize(data.len() + row, 0),
            }
            data.resize(data.len() + (stride - row), 0);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(stride as u32),
                rows_per_image: Some(height),
            },
            size,
        );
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
    pub fn render_to_rgba(
        &mut self,
        plan: &RenderPlan,
        canvas: &CanvasPlan,
    ) -> Result<Vec<u8>, RendererError> {
        let width = plan.viewport[0].max(1);
        let height = plan.viewport[1].max(1);

        self.prepare_frame(plan, canvas);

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

}

/// The pipeline that draws the canvas lines.
///
/// A line is a band of a fixed number of pixels, with soft edges, and the
/// corners of the band are worked out on the computer, so every line is
/// one instance of the same shape.
fn create_line_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    over_everything: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if over_everything {
            "alita canvas gizmo line pipeline"
        } else {
            "alita canvas line pipeline"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<Band>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &band_attributes(),
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(depth_of(over_everything)),
        multisample: multisample_state(),
        multiview_mask: None,
        cache: None,
    })
}

/// The pipeline that draws the canvas triangles.
///
/// No layer draws triangles yet: the canvas is a set of lines. The path is
/// here for the layer that will draw a filled shape.
fn create_triangle_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    over_everything: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(if over_everything {
            "alita canvas gizmo triangle pipeline"
        } else {
            "alita canvas triangle pipeline"
        }),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vertex_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<CanvasVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![
                    0 => Float32x3,
                    1 => Float32x4,
                ],
            })],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fragment_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(depth_of(over_everything)),
        multisample: multisample_state(),
        multiview_mask: None,
        cache: None,
    })
}

/// The attributes of a band, in the order the shader reads them.
///
/// The order is the order of the fields of [Band]: the test holds the two
/// to each other, so that a field moved in the band does not quietly
/// change what the shader reads.
fn band_attributes() -> [wgpu::VertexAttribute; 8] {
    wgpu::vertex_attr_array![
        0 => Float32x4,
        1 => Float32x4,
        2 => Float32x4,
        3 => Float32x4,
        4 => Float32x2,
        5 => Float32x2,
        6 => Float32x4,
        7 => Float32,
    ]
}

/// The samples of the picture.
///
/// The picture is drawn with more than one sample per pixel, so that the
/// edges of the things in it are smooth.
fn multisample_state() -> wgpu::MultisampleState {
    wgpu::MultisampleState {
        count: SAMPLES,
        mask: !0,
        alpha_to_coverage_enabled: false,
    }
}

/// The depth rule of the canvas.
///
/// The canvas never writes to the depth buffer. The gizmo pass is drawn
/// over everything else, so it is not tested against the depth of the
/// scene at all: the things standing in front do not hide it. The other
/// passes are tested against it, so that the grid disappears behind the
/// things of the scene.
fn depth_of(over_everything: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: Some(if over_everything {
            wgpu::CompareFunction::Always
        } else {
            wgpu::CompareFunction::LessEqual
        }),
        stencil: Default::default(),
        bias: Default::default(),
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
/// What happens where a picture runs out.
fn address_mode(wrap: Wrap) -> wgpu::AddressMode {
    match wrap {
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
        Wrap::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
    }
}

/// How a picture is made bigger or smaller.
fn filter_mode(filter: Filter) -> wgpu::FilterMode {
    match filter {
        Filter::Nearest => wgpu::FilterMode::Nearest,
        Filter::Linear => wgpu::FilterMode::Linear,
    }
}

pub fn reference_shade(material: &MaterialParams, normal: alita_geom::Vec3) -> [f32; 4] {
    alita_compose::shade(material, normal, alita_geom::Vec3::new(-0.4, 0.8, 0.45))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alita_compose::Camera;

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
    fn the_attributes_of_a_band_match_its_fields() {
        // The shader reads a band by the order of its fields, so the two
        // have to agree. A field moved in the band would otherwise be read
        // as the wrong thing, and nothing would say so.
        let attributes = band_attributes();
        let corner = std::mem::size_of::<[f32; 4]>();
        let corners = std::mem::offset_of!(Band, corners);
        let expected = [
            corners,
            corners + corner,
            corners + 2 * corner,
            corners + 3 * corner,
            std::mem::offset_of!(Band, start),
            std::mem::offset_of!(Band, end),
            std::mem::offset_of!(Band, color),
            std::mem::offset_of!(Band, half_width),
        ];
        for (attribute, offset) in attributes.iter().zip(expected.iter()) {
            assert_eq!(
                attribute.offset as usize, *offset,
                "the attribute at {} is at the wrong place",
                attribute.shader_location
            );
        }
        // The last attribute has to fit inside the band.
        let last = attributes.last().expect("the band has attributes");
        assert!(
            last.offset as usize + last.format.size() as usize <= std::mem::size_of::<Band>(),
            "the band is too small for its attributes"
        );
    }

    #[test]
    fn the_shaders_have_the_expected_entries() {
        assert!(SCENE_SHADER.contains("vertex_main"));
        assert!(SCENE_SHADER.contains("fragment_main"));
        assert!(CANVAS_SHADER.contains("vertex_main"));
        assert!(CANVAS_LINE_SHADER.contains("vertex_main"));
        assert!(CANVAS_LINE_SHADER.contains("fragment_main"));
        assert!(BLIT_SHADER.contains("fragment_main"));
    }
}
