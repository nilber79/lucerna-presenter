//! Pictures from outside GPUI, such as frames of a video, each in textures
//! of its own.

use std::{
    collections::HashMap,
    slice,
    sync::{Arc, Weak},
};

use anyhow::{Context, Result};
use gpui::{
    Bounds, DevicePixels, DxgiTexture, PaintSurface, ScaledPixels, Size, SurfaceContent,
    SurfaceFrame, SurfaceSource, SurfaceStreamId, SurfaceImage, SurfaceLayout,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, S_OK},
        Graphics::{
            Direct3D11::{
                D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
                ID3D11Device, ID3D11DeviceContext, ID3D11ShaderResourceView, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIKeyedMutex,
            },
        },
    },
    core::Interface,
};

/// The first of the slots for the planes after the first one.
const CHROMA_SLOT: u32 = 4;

/// How long to wait for the other device to finish with a shared texture.
/// It has: textures are only drawn into while no frame has them.
const MUTEX_TIMEOUT_MS: u32 = 50;

/// A surface as the shader reads it.
#[repr(C)]
pub(crate) struct SurfaceInstance {
    bounds: Bounds<ScaledPixels>,
    content_mask: Bounds<ScaledPixels>,
    to_rgb: [[f32; 4]; 3],
    opacity: f32,
    layout: u32,
    pad: [u32; 2],
}

impl SurfaceInstance {
    pub(crate) fn new(surface: &PaintSurface) -> Self {
        let SurfaceSource::Frame(frame) = &surface.source;
        let (to_rgb, layout) = match frame.content() {
            SurfaceContent::Dxgi { .. } => ([[0.0; 4]; 3], 0),
            SurfaceContent::Memory(image) => (
                image.colors.to_rgb(),
                match image.layout {
                    SurfaceLayout::Bgra => 0,
                    SurfaceLayout::Nv12 => 1,
                    SurfaceLayout::I420 => 2,
                },
            ),
        };
        Self {
            bounds: surface.bounds,
            content_mask: surface.content_mask.bounds,
            to_rgb,
            opacity: surface.opacity,
            layout,
            pad: [0; 2],
        }
    }
}

/// The textures of the surfaces in a window.
#[derive(Default)]
pub(crate) struct SurfaceTextures {
    uploaded: HashMap<SurfaceStreamId, Uploaded>,
    shared: HashMap<u64, Shared>,
}

/// The planes of a stream's newest frame.
struct Uploaded {
    layout: SurfaceLayout,
    size: Size<DevicePixels>,
    sequence: Option<u64>,
    textures: Vec<ID3D11Texture2D>,
    views: Vec<Option<ID3D11ShaderResourceView>>,
}

/// A texture of another device, opened on ours.
struct Shared {
    texture: Weak<DxgiTexture>,
    mutex: IDXGIKeyedMutex,
    view: Option<ID3D11ShaderResourceView>,
}

impl SurfaceTextures {
    /// Uploads the frames that are new and opens the textures that are, and
    /// lets go of what isn't used anymore. A frame that can't be shown is
    /// marked and left out: that must not stop the window from drawing.
    pub(crate) fn prepare(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        surfaces: &[PaintSurface],
    ) {
        self.shared.retain(|_, s| s.texture.strong_count() > 0);
        self.uploaded.retain(|stream, _| {
            surfaces.iter().any(|surface| {
                let SurfaceSource::Frame(frame) = &surface.source;
                frame.stream() == *stream
            })
        });
        for surface in surfaces {
            let SurfaceSource::Frame(frame) = &surface.source;
            if frame.has_failed() {
                continue;
            }
            let ready = match frame.content() {
                SurfaceContent::Memory(image) => self.upload(device, context, frame, image),
                SurfaceContent::Dxgi { texture, .. } => self.open(device, texture),
            };
            if let Err(error) = ready {
                log::error!("a surface can't be drawn: {error:#}");
                frame.set_failed();
            }
        }
    }

    fn upload(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        frame: &SurfaceFrame,
        image: &SurfaceImage,
    ) -> Result<()> {
        let (layout, size) = (image.layout, frame.size());
        let fits = self
            .uploaded
            .get(&frame.stream())
            .is_some_and(|u| u.layout == layout && u.size == size);
        if !fits {
            let new = Uploaded::new(device, layout, size)?;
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
            // SAFETY: `bytes` has every row that the texture's size asks for.
            unsafe {
                context.UpdateSubresource(
                    texture,
                    0,
                    None,
                    bytes.as_ptr().cast(),
                    stride as u32,
                    0,
                )
            };
        }
        uploaded.sequence = Some(frame.sequence());
        Ok(())
    }

    fn open(&mut self, device: &ID3D11Device, texture: &Arc<DxgiTexture>) -> Result<()> {
        if self.shared.contains_key(&texture.id()) {
            return Ok(());
        }
        let mut opened: Option<ID3D11Texture2D> = None;
        // SAFETY: `texture` keeps what the handle names; if the handle is of
        // another adapter, the call fails.
        unsafe { device.OpenSharedResource(HANDLE(texture.handle() as _), &mut opened) }
            .context("opening a shared texture")?;
        let opened = opened.context("no shared texture")?;
        let mutex = opened.cast().context("it has no keyed mutex")?;
        let view = create_view(device, &opened)?;
        self.shared.insert(
            texture.id(),
            Shared {
                texture: Arc::downgrade(texture),
                mutex,
                view,
            },
        );
        Ok(())
    }

    /// Draws a surface with its textures in place; does nothing when it has
    /// none.
    pub(crate) fn draw_with(
        &self,
        context: &ID3D11DeviceContext,
        surface: &PaintSurface,
        draw: impl FnOnce(&[Option<ID3D11ShaderResourceView>]) -> Result<()>,
    ) -> Result<()> {
        let SurfaceSource::Frame(frame) = &surface.source;
        match frame.content() {
            SurfaceContent::Memory(_) => {
                let Some(uploaded) = self.uploaded.get(&frame.stream()) else {
                    return Ok(());
                };
                let (first, chroma) = uploaded.views.split_at(1);
                // SAFETY: the views belong to this context's device.
                unsafe { context.PSSetShaderResources(CHROMA_SLOT, Some(chroma)) };
                let drawn = draw(first);
                // SAFETY: as above.
                unsafe { context.PSSetShaderResources(CHROMA_SLOT, Some(&[None, None])) };
                drawn
            }
            SurfaceContent::Dxgi { texture, .. } => {
                let Some(shared) = self.shared.get(&texture.id()) else {
                    return Ok(());
                };
                // The safe wrapper takes a timeout for success.
                // SAFETY: `mutex` is a live COM object.
                let taken = unsafe {
                    (Interface::vtable(&shared.mutex).AcquireSync)(
                        Interface::as_raw(&shared.mutex),
                        0,
                        MUTEX_TIMEOUT_MS,
                    )
                };
                if taken != S_OK {
                    log::error!("a shared texture is not free: {taken:?}");
                    frame.set_failed();
                    return Ok(());
                }
                let drawn = draw(slice::from_ref(&shared.view));
                // SAFETY: the mutex was taken above.
                unsafe { shared.mutex.ReleaseSync(0) }.context("giving a shared texture back")?;
                drawn
            }
        }
    }
}

impl Uploaded {
    fn new(device: &ID3D11Device, layout: SurfaceLayout, size: Size<DevicePixels>) -> Result<Self> {
        let mut textures = Vec::new();
        let mut views = Vec::new();
        for index in 0..layout.planes() {
            let (width, height) = layout.plane_size(index, size);
            let desc = D3D11_TEXTURE2D_DESC {
                Width: width,
                Height: height,
                MipLevels: 1,
                ArraySize: 1,
                Format: match layout.values(index) {
                    1 => DXGI_FORMAT_R8_UNORM,
                    2 => DXGI_FORMAT_R8G8_UNORM,
                    _ => DXGI_FORMAT_B8G8R8A8_UNORM,
                },
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut texture = None;
            // SAFETY: `desc` is valid and `texture` receives the new object.
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }
                .context("creating a plane's texture")?;
            let texture = texture.context("no texture")?;
            views.push(create_view(device, &texture)?);
            textures.push(texture);
        }
        Ok(Self {
            layout,
            size,
            sequence: None,
            textures,
            views,
        })
    }
}

fn create_view(
    device: &ID3D11Device,
    texture: &ID3D11Texture2D,
) -> Result<Option<ID3D11ShaderResourceView>> {
    let mut view = None;
    // SAFETY: `texture` belongs to `device`.
    unsafe { device.CreateShaderResourceView(texture, None, Some(&mut view)) }
        .context("creating a surface's view")?;
    Ok(view)
}
