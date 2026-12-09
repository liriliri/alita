//! Drawing a frame.
//!
//! The scene is drawn first and the canvas over it, so the canvas is tested
//! against the depth of the scene: the parts of an object that stand in
//! front hide the grid. The finished picture is in the offscreen target, and
//! the blit puts it on the screen.

use alita_compose::{CanvasLine, CanvasPlan, MaterialTextures, Pass, RenderPlan};
use wgpu::util::DeviceExt;

use crate::band::{BAND_CORNERS, Band, band_of};
use crate::Renderer;

impl Renderer {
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

    /// Show the finished picture in a render pass.
    ///
    /// This is the step that puts the scene on the screen: the offscreen
    /// texture is drawn over the whole target.
    pub fn blit(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.blit_pipeline);
        pass.set_bind_group(0, &self.blit_bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
