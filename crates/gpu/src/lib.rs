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
//!
//! # What is in this crate
//!
//! One file for each part of the renderer: the shaders it draws with, the
//! pipelines it draws through, the offscreen target it draws into, the
//! pictures of the materials, the frames it draws and the pictures it reads
//! back. The renderer itself ties them together.

mod band;
mod frame;
mod pipeline;
mod readback;
mod renderer;
mod shader;
mod target;
mod texture;

pub use renderer::{Renderer, RendererError};
pub use shader::{Globals, reference_shade};

/// How many samples each pixel of the picture holds.
///
/// The picture is drawn with more than one sample per pixel and the
/// samples are resolved into the picture that is shown, so that the edges
/// of the things in it are smooth. This is what the viewport of Blender
/// does, and it is the difference between a picture and a staircase.
pub(crate) const SAMPLES: u32 = 4;
