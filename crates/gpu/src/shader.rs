//! The shaders the renderer draws with.
//!
//! The scene is drawn as lit surfaces, the canvas as lines and marks that
//! carry their own colour, and the finished picture is put on the screen by
//! a shader that samples the offscreen texture. The scene and the canvas
//! read the same uniforms: the matrix of the camera and the light.

use alita_compose::MaterialParams;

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

/// The shaders, as the device holds them.
pub(crate) struct Shaders {
    /// The shader the scene is drawn with.
    pub(crate) scene: wgpu::ShaderModule,
    /// The shader the canvas is drawn with.
    pub(crate) canvas: wgpu::ShaderModule,
    /// The shader the canvas lines are drawn with.
    pub(crate) line: wgpu::ShaderModule,
    /// The shader the finished picture is put on the screen with.
    pub(crate) blit: wgpu::ShaderModule,
}

impl Shaders {
    /// The shaders of a device.
    pub fn new(device: &wgpu::Device) -> Self {
        Self {
            scene: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("alita scene shader"),
                source: wgpu::ShaderSource::Wgsl(SCENE_SHADER.into()),
            }),
            canvas: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("alita canvas shader"),
                source: wgpu::ShaderSource::Wgsl(CANVAS_SHADER.into()),
            }),
            line: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("alita canvas line shader"),
                source: wgpu::ShaderSource::Wgsl(CANVAS_LINE_SHADER.into()),
            }),
            blit: device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("alita blit shader"),
                source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
            }),
        }
    }
}

/// The uniforms the shaders read, and the group that points at them.
pub(crate) struct Uniforms {
    /// The layout the shaders are bound with.
    pub(crate) layout: wgpu::BindGroupLayout,
    /// The buffer the numbers are in.
    pub(crate) buffer: wgpu::Buffer,
    /// The group that points at the buffer.
    pub(crate) bind_group: wgpu::BindGroup,
}

impl Uniforms {
    /// The uniforms of a device.
    pub fn new(device: &wgpu::Device) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("alita globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("alita globals bind group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });

        Self {
            layout,
            buffer,
            bind_group,
        }
    }
}

/// The colour a material shows as, for the CPU-side reference.
pub fn reference_shade(material: &MaterialParams, normal: alita_geom::Vec3) -> [f32; 4] {
    alita_compose::shade(material, normal, alita_geom::Vec3::new(-0.4, 0.8, 0.45))
}
