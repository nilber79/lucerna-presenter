//! Reads what was drawn back from the graphics card without waiting for it.

use std::{collections::VecDeque, mem, slice, sync::Arc};

use anyhow::{Context, Result};
use gpui::{CapturedFrame, DevicePixels, FrameCapture, PendingFrame, Size};
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT,
        D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        D3D11_USAGE_STAGING, D3D11_VIEWPORT, ID3D11DepthStencilView, ID3D11Device,
        ID3D11DeviceContext, ID3D11RenderTargetView, ID3D11Texture2D,
    },
    Dxgi::{
        Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
        DXGI_ERROR_WAS_STILL_DRAWING,
    },
};

use crate::directx_renderer::create_depth_stencil_texture_and_view;

/// A texture to draw into instead of a window, and those its pictures come
/// back in.
pub(crate) struct CaptureTarget {
    size: Size<DevicePixels>,
    texture: ID3D11Texture2D,
    view: Option<ID3D11RenderTargetView>,
    depth: Option<ID3D11DepthStencilView>,
    viewport: D3D11_VIEWPORT,
    /// Copies the graphics card may still be working on, oldest first.
    copies: VecDeque<(ID3D11Texture2D, PendingFrame)>,
    free: Vec<ID3D11Texture2D>,
}

impl CaptureTarget {
    pub(crate) fn new(device: &ID3D11Device, size: Size<DevicePixels>) -> Result<Self> {
        let (width, height) = (size.width.0.max(1) as u32, size.height.0.max(1) as u32);
        let desc = D3D11_TEXTURE2D_DESC {
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            Usage: D3D11_USAGE_DEFAULT,
            ..description(width, height)
        };
        let texture = create_texture(device, &desc)?;
        let mut view = None;
        // SAFETY: The texture was just made with this device as a render target.
        unsafe { device.CreateRenderTargetView(&texture, None, Some(&mut view))? };
        let (_, depth) = create_depth_stencil_texture_and_view(device, width, height)?;
        Ok(Self {
            size,
            texture,
            view,
            depth,
            viewport: D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            },
            copies: VecDeque::new(),
            free: Vec::new(),
        })
    }

    pub(crate) fn size(&self) -> Size<DevicePixels> {
        self.size
    }

    /// Trades places with what the window draws into. Doing it again takes it
    /// back.
    pub(crate) fn swap(
        &mut self,
        view: &mut Option<ID3D11RenderTargetView>,
        depth: &mut Option<ID3D11DepthStencilView>,
        viewport: &mut D3D11_VIEWPORT,
    ) {
        mem::swap(&mut self.view, view);
        mem::swap(&mut self.depth, depth);
        mem::swap(&mut self.viewport, viewport);
    }

    /// Has the picture copied to where the program can read it.
    pub(crate) fn copy(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        capture: &Arc<FrameCapture>,
    ) -> Result<()> {
        let copy = match self.free.pop() {
            Some(copy) => copy,
            None => {
                let (width, height) = (self.size.width.0 as u32, self.size.height.0 as u32);
                let desc = D3D11_TEXTURE2D_DESC {
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..description(width, height)
                };
                create_texture(device, &desc)?
            }
        };
        // SAFETY: Both textures belong to this device and have the same size
        // and format. Nothing is presented, so the work has to be sent off.
        unsafe {
            context.CopyResource(&copy, &self.texture);
            context.Flush();
        }
        self.copies.push_back((copy, capture.begin()));
        Ok(())
    }

    /// Hands over the pictures that have arrived.
    pub(crate) fn hand_over(&mut self, context: &ID3D11DeviceContext) -> Result<()> {
        while let Some((copy, pending)) = self.copies.pop_front() {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
            // SAFETY: A staging texture the program may read.
            let result = unsafe { context.Map(&copy, 0, D3D11_MAP_READ, flags, Some(&mut mapped)) };
            if let Err(error) = result {
                if error.code() == DXGI_ERROR_WAS_STILL_DRAWING {
                    self.copies.push_front((copy, pending));
                    return Ok(());
                }
                return Err(error).context("reading a captured frame");
            }
            let (width, height) = (self.size.width.0 as usize, self.size.height.0 as usize);
            let stride = mapped.RowPitch as usize;
            // SAFETY: While mapped, that many bytes can be read there: every
            // row but the last has its full pitch.
            let bytes = unsafe {
                slice::from_raw_parts(
                    mapped.pData as *const u8,
                    stride * (height - 1) + width * 4,
                )
            };
            pending.deliver(CapturedFrame {
                bytes,
                stride,
                width,
                height,
                is_rgba: false,
            });
            // SAFETY: It was mapped above, and `bytes` isn't used anymore.
            unsafe { context.Unmap(&copy, 0) };
            self.free.push(copy);
        }
        Ok(())
    }
}

fn description(width: u32, height: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    }
}

fn create_texture(device: &ID3D11Device, desc: &D3D11_TEXTURE2D_DESC) -> Result<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: The description is complete, and no data is given.
    unsafe { device.CreateTexture2D(desc, None, Some(&mut texture))? };
    texture.context("creating a texture for captured frames")
}
