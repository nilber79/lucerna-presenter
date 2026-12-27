//! Pictures from outside GPUI, such as frames of a video, each in textures
//! of its own.

use std::num::NonZeroU64;

use anyhow::{Context as _, Result};

use gpui::{
    DevicePixels, PaintSurface, Size, SurfaceContent, SurfaceFrame, SurfaceSource, SurfaceStreamId,
    SurfaceImage, SurfaceLayout,
};
use gpui_util::collections::FxHashMap;

use crate::wgpu_renderer::SurfaceParams;

/// The textures of the surfaces in a window.
#[derive(Default)]
pub(crate) struct SurfaceTextures {
    uploaded: FxHashMap<SurfaceStreamId, Uploaded>,
    /// What each surface of the scene is drawn with, in the scene's order.
    /// `None` for one that can't be shown.
    bindings: Vec<Option<wgpu::BindGroup>>,
}

/// The planes of a stream's newest frame.
struct Uploaded {
    layout: SurfaceLayout,
    size: Size<DevicePixels>,
    sequence: Option<u64>,
    textures: Vec<wgpu::Texture>,
    views: Vec<wgpu::TextureView>,
}

impl SurfaceTextures {
    /// Uploads the frames that are new and lets go of the streams that
    /// aren't in the scene anymore. A frame that can't be shown is marked
    /// and left out: that must not stop the window from drawing.
    pub(crate) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bind_group_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        max_texture_size: u32,
        surfaces: &[PaintSurface],
    ) {
        self.uploaded
            .retain(|stream, _| surfaces.iter().any(|s| frame_of(s).stream() == *stream));
        self.bindings.clear();
        for surface in surfaces {
            let frame = frame_of(surface);
            let SurfaceContent::Memory(image) = frame.content();
            let bindings = if frame.has_failed() {
                None
            } else {
                self.upload(device, queue, max_texture_size, frame, image)
                    .and_then(|_| {
                        self.bind(device, queue, bind_group_layout, sampler, surface, image)
                    })
                    .inspect_err(|error| {
                        log::error!("a surface can't be drawn: {error:#}");
                        frame.set_failed();
                    })
                    .ok()
            };
            self.bindings.push(bindings);
        }
    }

    /// What the scene's surface `index` is drawn with.
    pub(crate) fn bindings(&self, index: usize) -> Option<&wgpu::BindGroup> {
        self.bindings.get(index)?.as_ref()
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        max_texture_size: u32,
        frame: &SurfaceFrame,
        image: &SurfaceImage,
    ) -> Result<()> {
        let (layout, size) = (image.layout, frame.size());
        let (width, height) = layout.plane_size(0, size);
        anyhow::ensure!(
            width <= max_texture_size && height <= max_texture_size,
            "{width} by {height} is more than the graphics card takes"
        );
        let fits = self
            .uploaded
            .get(&frame.stream())
            .is_some_and(|u| u.layout == layout && u.size == size);
        if !fits {
            let new = Uploaded::new(device, layout, size);
            self.uploaded.insert(frame.stream(), new);
        }
        let uploaded = self
            .uploaded
            .get_mut(&frame.stream())
            .context("textures missing")?;
        if uploaded.sequence == Some(frame.sequence()) {
            return Ok(());
        }
        for (index, texture) in uploaded.textures.iter().enumerate() {
            let (width, height) = layout.plane_size(index, size);
            let (bytes, stride) = image.planes.plane(index);
            let row = width as usize * layout.values(index);
            anyhow::ensure!(
                stride >= row && bytes.len() >= stride * (height as usize - 1) + row,
                "plane {index} is too short"
            );
            queue.write_texture(
                texture.as_image_copy(),
                bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride as u32),
                    rows_per_image: None,
                },
                texture.size(),
            );
        }
        uploaded.sequence = Some(frame.sequence());
        Ok(())
    }

    fn bind(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        surface: &PaintSurface,
        image: &SurfaceImage,
    ) -> Result<wgpu::BindGroup> {
        let uploaded = self
            .uploaded
            .get(&frame_of(surface).stream())
            .context("textures missing")?;
        let params = SurfaceParams {
            bounds: surface.bounds.into(),
            content_mask: surface.content_mask.bounds.into(),
            to_rgb: image.colors.to_rgb(),
            opacity: surface.opacity,
            layout: match image.layout {
                SurfaceLayout::Bgra => 0,
                SurfaceLayout::Nv12 => 1,
                SurfaceLayout::I420 => 2,
            },
            pad: [0; 2],
        };
        let bytes = bytemuck::bytes_of(&params);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("surface_params"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytes);
        let plane = |binding, index: usize| wgpu::BindGroupEntry {
            binding,
            // The last plane stands in for those that a layout doesn't have.
            resource: wgpu::BindingResource::TextureView(
                &uploaded.views[index.min(uploaded.views.len() - 1)],
            ),
        };
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("surface_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: NonZeroU64::new(bytes.len() as u64),
                    }),
                },
                plane(1, 0),
                plane(2, 1),
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                plane(4, 2),
            ],
        }))
    }
}

fn frame_of(surface: &PaintSurface) -> &SurfaceFrame {
    let SurfaceSource::Frame(frame) = &surface.source;
    frame
}

impl Uploaded {
    fn new(device: &wgpu::Device, layout: SurfaceLayout, size: Size<DevicePixels>) -> Self {
        let textures: Vec<_> = (0..layout.planes())
            .map(|index| {
                let (width, height) = layout.plane_size(index, size);
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("surface_plane"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: match layout.values(index) {
                        1 => wgpu::TextureFormat::R8Unorm,
                        2 => wgpu::TextureFormat::Rg8Unorm,
                        _ => wgpu::TextureFormat::Bgra8Unorm,
                    },
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
            })
            .collect();
        Self {
            layout,
            size,
            sequence: None,
            views: textures
                .iter()
                .map(|t| t.create_view(&wgpu::TextureViewDescriptor::default()))
                .collect(),
            textures,
        }
    }
}
