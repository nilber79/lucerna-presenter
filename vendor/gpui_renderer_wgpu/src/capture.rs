//! Reads what was drawn back from the graphics card without waiting for it.

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{CapturedFrame, DevicePixels, PendingFrame, Size};

/// A texture to draw into instead of a window, and the buffers its pictures
/// come back in.
pub(crate) struct CaptureTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    free: Arc<Mutex<Vec<wgpu::Buffer>>>,
}

impl CaptureTarget {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        size: Size<DevicePixels>,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("capture_target"),
            size: wgpu::Extent3d {
                width: size.width.0.max(1) as u32,
                height: size.height.0.max(1) as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            texture,
            view,
            free: Arc::default(),
        }
    }

    pub(crate) fn size(&self) -> Size<DevicePixels> {
        Size {
            width: DevicePixels(self.texture.width() as i32),
            height: DevicePixels(self.texture.height() as i32),
        }
    }

    pub(crate) fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Copies the picture into a buffer, which is handed over once the
    /// graphics card is done and the device is polled.
    pub(crate) fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue, pending: PendingFrame) {
        let (width, height) = (self.texture.width(), self.texture.height());
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let free = self.free.lock().unwrap_or_else(PoisonError::into_inner).pop();
        let buffer = free.unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("capture_buffer"),
                size: u64::from(stride) * u64::from(height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            })
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("capture_encoder"),
        });
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(height),
                },
            },
            self.texture.size(),
        );
        queue.submit(std::iter::once(encoder.finish()));

        let is_rgba = matches!(
            self.texture.format().remove_srgb_suffix(),
            wgpu::TextureFormat::Rgba8Unorm
        );
        let free = self.free.clone();
        let mapped = buffer.clone();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            if let Err(error) = result {
                log::error!("reading a captured frame: {error}");
                return;
            }
            match mapped.slice(..).get_mapped_range() {
                Ok(bytes) => pending.deliver(CapturedFrame {
                    bytes: &bytes,
                    stride: stride as usize,
                    width: width as usize,
                    height: height as usize,
                    is_rgba,
                }),
                Err(error) => log::error!("reading a captured frame: {error}"),
            }
            mapped.unmap();
            free.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(mapped);
        });
    }
}
