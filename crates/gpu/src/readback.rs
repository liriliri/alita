//! Reading the finished picture back.
//!
//! This is the headless path: the command line renders a scene and writes
//! the pixels into a picture file. The picture is drawn into a target that
//! can be copied back, and the rows are unpadded on the way out.

use alita_compose::{CanvasPlan, RenderPlan};

use crate::{Renderer, RendererError};

impl Renderer {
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
