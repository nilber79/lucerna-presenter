//! Reads what was drawn back from the graphics card without waiting for it.

use std::{cell::Cell, ptr, sync::Arc};

use anyhow::{Context as _, Result};
use block2::RcBlock;
use gpui::{CapturedFrame, DevicePixels, PendingFrame, Size};
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{
    MTLBlitCommandEncoder, MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandEncoder, MTLDevice,
    MTLOrigin, MTLPixelFormat, MTLRegion, MTLSize, MTLStorageMode, MTLTexture,
    MTLTextureDescriptor, MTLTextureUsage,
};
use parking_lot::Mutex;

type Texture = Retained<ProtocolObject<dyn MTLTexture>>;

/// The textures to draw into instead of a window.
pub(crate) struct CaptureTarget {
    size: Size<DevicePixels>,
    /// Whether the program can read a texture where it is.
    shared: bool,
    free: Arc<Mutex<Vec<Texture>>>,
}

impl CaptureTarget {
    pub(crate) fn new(size: Size<DevicePixels>, is_apple_gpu: bool) -> Self {
        Self {
            size,
            // Like the atlas: only Apple GPUs have shared textures on macOS,
            // and iOS has no managed ones.
            shared: cfg!(target_os = "ios") || is_apple_gpu,
            free: Arc::default(),
        }
    }

    pub(crate) fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// A texture nothing is using.
    pub(crate) fn texture(&self, device: &ProtocolObject<dyn MTLDevice>) -> Result<Texture> {
        if let Some(texture) = self.free.lock().pop() {
            return Ok(texture);
        }
        let descriptor = MTLTextureDescriptor::new();
        // SAFETY: The dimensions are positive and this descriptor creates a 2D texture.
        unsafe {
            descriptor.setWidth(self.size.width.0.max(1) as usize);
            descriptor.setHeight(self.size.height.0.max(1) as usize);
        }
        descriptor.setPixelFormat(MTLPixelFormat::BGRA8Unorm);
        descriptor.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        descriptor.setStorageMode(if self.shared {
            MTLStorageMode::Shared
        } else {
            MTLStorageMode::Managed
        });
        device
            .newTextureWithDescriptor(&descriptor)
            .context("allocating a texture for captured frames")
    }

    /// Sends off the drawing. The picture is handed over from one of Metal's
    /// threads once it is done.
    pub(crate) fn read(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        texture: Texture,
        pending: PendingFrame,
    ) -> Result<()> {
        if !self.shared {
            let blit = command_buffer
                .blitCommandEncoder()
                .context("creating blit command encoder")?;
            blit.synchronizeResource(ProtocolObject::from_ref(&*texture));
            blit.endEncoding();
        }
        let (width, height) = (texture.width(), texture.height());
        let free = self.free.clone();
        let drawn = Cell::new(Some((texture, pending)));
        let block = RcBlock::new(
            move |command_buffer: ptr::NonNull<ProtocolObject<dyn MTLCommandBuffer>>| {
                let Some((texture, pending)) = drawn.take() else {
                    return;
                };
                // SAFETY: Metal passes the finished command buffer.
                let status = unsafe { command_buffer.as_ref() }.status();
                if status == MTLCommandBufferStatus::Completed {
                    let stride = width * 4;
                    let mut bytes = vec![0u8; stride * height];
                    let region = MTLRegion {
                        origin: MTLOrigin { x: 0, y: 0, z: 0 },
                        size: MTLSize {
                            width,
                            height,
                            depth: 1,
                        },
                    };
                    // SAFETY: The buffer has room for the whole region, and
                    // the graphics card is done with the texture.
                    unsafe {
                        texture.getBytes_bytesPerRow_fromRegion_mipmapLevel(
                            ptr::NonNull::from(bytes.as_mut_slice()).cast(),
                            stride,
                            region,
                            0,
                        );
                    }
                    pending.deliver(CapturedFrame {
                        bytes: &bytes,
                        stride,
                        width,
                        height,
                        is_rgba: false,
                    });
                }
                free.lock().push(texture);
            },
        );
        // SAFETY: Metal copies the live block and invokes it once after this
        // frame completes. Its captures own the texture, which nothing else
        // touches until it is back among the free ones.
        unsafe {
            command_buffer.addCompletedHandler(RcBlock::as_ptr(&block));
        }
        command_buffer.commit();
        Ok(())
    }
}
