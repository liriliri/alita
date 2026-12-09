//! The pictures of the materials, given to the GPU.
//!
//! The renderer keeps the pictures it has already given to the GPU and
//! gives them again only when they have changed, so a picture is uploaded
//! once however many frames it is in. A material without a picture is
//! drawn with a stand-in: a white one for the colour, a white one of
//! numbers for the roughness and the metallicness, and a flat one for the
//! normal.

use std::sync::Arc;

use alita_compose::{PictureKind, PlanTexture};
use alita_scene::{DecodedImage, Filter, Wrap};

use crate::renderer::Renderer;

/// A picture that has been given to the GPU.
pub(crate) struct TextureEntry {
    /// The size of the picture and the way it is sampled, so that the same
    /// picture with another sampler is given again.
    pub(crate) key: TextureKey,
    /// The picture itself, kept so that it stays in memory as long as the
    /// texture does, and so that the same picture is recognised.
    pub(crate) image: Arc<DecodedImage>,
    /// The bind group that hands the picture to the shader. It keeps the
    /// texture on the GPU alive.
    pub(crate) bind_group: wgpu::BindGroup,
}

/// What a picture is, so that the same one is not given to the GPU twice.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextureKey {
    width: u32,
    height: u32,
    kind: PictureKind,
    wrap_s: Wrap,
    wrap_t: Wrap,
    mag: Filter,
    min: Filter,
}

/// The layout the pictures of the materials are bound with.
pub(crate) fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
    })
}

/// The group that holds a white picture, for the materials that have none.
pub(crate) fn white(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::BindGroup {
    solid(
        device,
        queue,
        layout,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        [255, 255, 255, 255],
        "alita white",
    )
}

/// The group that holds a white picture of numbers, for the materials that
/// have no picture of the roughness and the metallicness.
///
/// A white picture holds a roughness of one, a metallicness of one and no
/// occlusion, so the numbers of the material are left as they are.
pub(crate) fn numbers(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::BindGroup {
    solid(
        device,
        queue,
        layout,
        wgpu::TextureFormat::Rgba8Unorm,
        [255, 255, 255, 255],
        "alita white numbers",
    )
}

/// The group that holds a flat normal, for the materials that have no
/// picture of the normal.
///
/// The flat normal says that the surface faces straight out of itself.
pub(crate) fn flat_normal(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::BindGroup {
    solid(
        device,
        queue,
        layout,
        wgpu::TextureFormat::Rgba8Unorm,
        [128, 128, 255, 255],
        "alita flat normal",
    )
}

/// A picture of a single pixel, and the group that hands it to the shader.
fn solid(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    pixels: [u8; 4],
    label: &str,
) -> wgpu::BindGroup {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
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
    let view = texture.create_view(&Default::default());
    let sampler = device.create_sampler(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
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
    })
}

impl Renderer {
    /// Give the pictures of the plan to the GPU.
    ///
    /// The same picture is only given once: the ones that were given last
    /// time are used again when they are the same. A picture that is no
    /// longer in the plan is let go.
    pub(crate) fn upload_textures(&mut self, textures: &[PlanTexture]) -> Vec<wgpu::BindGroup> {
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
}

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
