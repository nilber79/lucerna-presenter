//! Video that stays on the graphics card (Windows). GStreamer decodes it
//! there and draws each frame into a texture that the app shares with it;
//! GPUI draws that texture. Nothing passes through memory, which 4K at 60
//! frames a second needs.
#![allow(unsafe_code)]

use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use gstreamer as gst;
use gstreamer::prelude::*;
use windows::{
    Win32::{
        Foundation::{HMODULE, S_OK},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1},
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
                ID3D11DeviceContext, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                CreateDXGIFactory1, IDXGIFactory1, IDXGIKeyedMutex, IDXGIResource,
            },
        },
    },
    core::Interface,
};

/// The most textures for one video. A few are on the way to the screens
/// while the next frame is drawn.
const MOST: usize = 8;

/// Whether videos stay on the card. The app turns it off when that doesn't
/// work on this computer.
static ON: AtomicBool = AtomicBool::new(true);

/// Whether new videos stay on the graphics card.
pub(crate) fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Chooses whether new videos stay on the graphics card.
pub(crate) fn turn(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// The graphics card the app draws with, for making and reading textures.
struct Card {
    /// Its number, as GStreamer counts them.
    adapter: i32,
    device: ID3D11Device,
    /// Only one thread at a time may use it.
    context: Mutex<ID3D11DeviceContext>,
}

/// The card, opened once. GPUI takes the first one that works too.
fn card() -> Option<&'static Card> {
    static CARD: OnceLock<Option<Card>> = OnceLock::new();
    CARD.get_or_init(|| {
        // SAFETY: it takes nothing.
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
        for adapter in 0.. {
            // SAFETY: past the last card it returns an error.
            let found = unsafe { factory.EnumAdapters1(adapter) }.ok()?;
            let (mut device, mut context) = (None, None);
            // SAFETY: the pointers are to live variables of the right types.
            let made = unsafe {
                D3D11CreateDevice(
                    &found,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            };
            if made.is_ok()
                && let (Some(device), Some(context)) = (device, context)
            {
                return Some(Card {
                    adapter: adapter as i32,
                    device,
                    context: Mutex::new(context),
                });
            }
        }
        None
    })
    .as_ref()
}

/// A texture that GStreamer draws into and the app's windows draw from.
struct Texture {
    texture: ID3D11Texture2D,
    handle: isize,
    size: (u32, u32),
}

impl Texture {
    fn new(card: &Card, size: (u32, u32)) -> windows::core::Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32,
        };
        let mut texture = None;
        // SAFETY: `desc` is valid and `texture` receives the new object.
        unsafe { card.device.CreateTexture2D(&desc, None, Some(&mut texture)) }?;
        let texture = texture.ok_or_else(windows::core::Error::empty)?;
        let resource: IDXGIResource = texture.cast()?;
        // SAFETY: the texture was made to be shared.
        let handle = unsafe { resource.GetSharedHandle() }?;
        Ok(Self {
            texture,
            handle: handle.0 as isize,
            size,
        })
    }

    /// Copies it to memory.
    fn read(&self) -> Option<crate::Pixels> {
        let card = card()?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.size.0,
            Height: self.size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut copy = None;
        // SAFETY: `desc` is valid and `copy` receives the new object.
        unsafe { card.device.CreateTexture2D(&desc, None, Some(&mut copy)) }.ok()?;
        let copy = copy?;
        let mutex: IDXGIKeyedMutex = self.texture.cast().ok()?;
        let context = card.context.lock().unwrap_or_else(|e| e.into_inner());
        // The safe wrapper takes a timeout for success.
        // SAFETY: `mutex` is a live object.
        let taken =
            unsafe { (Interface::vtable(&mutex).AcquireSync)(Interface::as_raw(&mutex), 0, 100) };
        if taken != S_OK {
            return None;
        }
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures are of this device and alike, and the mutex
        // was taken above.
        unsafe {
            context.CopyResource(&copy, &self.texture);
            let _ = mutex.ReleaseSync(0);
            context
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .ok()?;
        }
        let (row, rows) = (self.size.0 as usize * 4, self.size.1 as usize);
        let stride = mapped.RowPitch as usize;
        // SAFETY: the mapped memory has `rows` rows of `stride` bytes, the
        // last at least `row` long, until it is unmapped below.
        let bytes = unsafe {
            std::slice::from_raw_parts(mapped.pData.cast::<u8>(), stride * (rows - 1) + row)
        };
        let mut out = Vec::with_capacity(row * rows);
        for line in bytes.chunks(stride) {
            out.extend_from_slice(&line[..row]);
        }
        // SAFETY: it was mapped above and `bytes` isn't used anymore.
        unsafe { context.Unmap(&copy, 0) };
        Some((self.size.0, self.size.1, out))
    }
}

/// A frame in a texture on the graphics card.
#[derive(Clone)]
pub struct CardPixels {
    texture: Arc<Texture>,
    /// As long as this is kept, the texture isn't drawn into again.
    hold: Arc<()>,
    /// Tells its texture from every other.
    id: u64,
}

impl CardPixels {
    /// A number for its texture. The frames of a video take turns with a
    /// few textures.
    pub fn texture_id(&self) -> u64 {
        self.id
    }

    /// The texture's shared handle. Its keyed mutex is taken and given back
    /// with key 0.
    pub fn handle(&self) -> isize {
        self.texture.handle
    }

    /// Keeps the texture itself.
    pub fn owner(&self) -> Box<dyn std::any::Any + Send + Sync> {
        Box::new(self.texture.clone())
    }

    /// Keeps the frame's pixels in it.
    pub fn hold(&self) -> Box<dyn std::any::Any + Send + Sync> {
        Box::new(self.hold.clone())
    }

    /// Copies it to memory.
    pub(crate) fn read(&self) -> Option<crate::Pixels> {
        self.texture.read()
    }
}

/// The textures one video takes turns with.
#[derive(Default)]
struct Ring(Vec<CardPixels>);

impl Ring {
    /// A texture of this size that nothing draws from now.
    fn free(&mut self, card: &Card, size: (u32, u32)) -> Option<CardPixels> {
        self.0.retain(|t| t.texture.size == size);
        if let Some(at) = self.0.iter().position(|t| Arc::strong_count(&t.hold) == 1) {
            // To the end, so that they take turns.
            let free = self.0.remove(at);
            self.0.push(free.clone());
            return Some(free);
        }
        if self.0.len() >= MOST {
            return None;
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let new = CardPixels {
            texture: Arc::new(Texture::new(card, size).ok()?),
            hold: Arc::new(()),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        };
        self.0.push(new.clone());
        Some(new)
    }
}

/// Where a pipeline's video ends when it stays on the card: each frame goes
/// to `show`. `None` when this computer can't do that.
pub(crate) fn sink(
    show: impl Fn(CardPixels, (u32, u32), Option<f64>) + Send + Sync + 'static,
) -> Option<gst::Element> {
    let card = card()?;
    let sink = gst::ElementFactory::make("d3d11videosink")
        .property("adapter", card.adapter)
        .property("draw-on-shared-texture", true)
        // Players don't stretch pictures; the app fits them.
        .property("force-aspect-ratio", false)
        .build()
        .ok()?;
    let ring = Mutex::new(Ring::default());
    sink.connect("begin-draw", false, move |values| {
        let sink = values.first()?.get::<gst::Element>().ok()?;
        let caps = sink.static_pad("sink")?.current_caps()?;
        let info = caps.structure(0)?;
        let size = (
            info.get::<i32>("width").ok()?.max(1) as u32,
            info.get::<i32>("height").ok()?.max(1) as u32,
        );
        let fps = info
            .get::<gst::Fraction>("framerate")
            .ok()
            .filter(|f| f.numer() > 0 && f.denom() > 0)
            .map(|f| f64::from(f.numer()) / f64::from(f.denom()));
        // With every texture still on its way to a screen, this frame is
        // left out.
        let target = ring
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .free(card, size)?;
        let drawn = sink.emit_by_name::<bool>(
            "draw",
            &[
                &(target.handle() as *mut c_void),
                &(D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32),
                &0u64,
                &0u64,
            ],
        );
        if drawn {
            show(target, size, fps);
        }
        None
    });
    Some(sink)
}
