//! Packs and unpacks pictures with VMX, OMT's codec (`vendor/libvmx`).
#![allow(unsafe_code)]

use std::{
    ffi::{c_int, c_void},
    ptr::NonNull,
};

/// Whether this processor has the instructions that the codec is built for.
/// Every Intel or AMD desktop processor since about 2015 does.
pub fn is_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    return std::is_x86_feature_detected!("avx2")
        && std::is_x86_feature_detected!("bmi1")
        && std::is_x86_feature_detected!("bmi2")
        && std::is_x86_feature_detected!("lzcnt");
    #[cfg(not(target_arch = "x86_64"))]
    cfg!(target_arch = "aarch64")
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: c_int,
    height: c_int,
}

type Use = unsafe extern "C" fn(*mut c_void, *mut u8, c_int) -> c_int;

unsafe extern "C" {
    fn VMX_Create(size: Size, profile: c_int, colors: c_int) -> *mut c_void;
    fn VMX_Destroy(codec: *mut c_void);
    fn VMX_EncodeBGRA(codec: *mut c_void, from: *mut u8, stride: c_int, fields: c_int) -> c_int;
    fn VMX_EncodeBGRX(codec: *mut c_void, from: *mut u8, stride: c_int, fields: c_int) -> c_int;
    fn VMX_SaveTo(codec: *mut c_void, to: *mut u8, room: c_int) -> c_int;
    fn VMX_GetEncodedPreviewLength(codec: *mut c_void) -> c_int;
    fn VMX_LoadFrom(codec: *mut c_void, from: *mut u8, length: c_int) -> c_int;
    fn VMX_DecodeBGRA(codec: *mut c_void, to: *mut u8, stride: c_int) -> c_int;
    fn VMX_DecodeUYVY(codec: *mut c_void, to: *mut u8, stride: c_int) -> c_int;
}

/// How much of a picture is kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Quality {
    /// The least data.
    Low = 133,
    /// What OMT uses if nobody asks for something else.
    #[default]
    Medium = 166,
    /// The most data.
    High = 199,
}

/// The codec for pictures of one size.
pub struct Codec {
    codec: NonNull<c_void>,
    width: usize,
    height: usize,
}

// SAFETY: The codec has no ties to the thread it was made on, and everything
// that uses it needs `&mut`.
unsafe impl Send for Codec {}

impl Drop for Codec {
    fn drop(&mut self) {
        // SAFETY: It was made by `VMX_Create`, and nothing uses it anymore.
        unsafe { VMX_Destroy(self.codec.as_ptr()) }
    }
}

impl Codec {
    /// A codec for pictures of this size. `colors` is 601 or 709, or 0 for
    /// what is usual at that size. Pictures are at least 16 pixels across and
    /// down, and an even number across.
    pub fn new(width: u32, height: u32, quality: Quality, colors: u32) -> Option<Self> {
        let fits = (16..=7680).contains(&width) && (16..=4320).contains(&height);
        if !fits || width % 2 != 0 || !is_supported() {
            return None;
        }
        let colors = if matches!(colors, 601 | 709) {
            colors
        } else {
            0
        };
        let size = Size {
            width: width as c_int,
            height: height as c_int,
        };
        // SAFETY: The size is one it can do, and the numbers are its own.
        let codec = unsafe { VMX_Create(size, quality as c_int, colors as c_int) };
        Some(Self {
            codec: NonNull::new(codec)?,
            width: width as usize,
            height: height as usize,
        })
    }

    /// Packs a picture of blue, green, red and alpha, without anything
    /// between its rows, and adds it to `to`. Says how many bytes at the
    /// start are enough for a small preview.
    pub fn pack(&mut self, picture: &[u8], has_alpha: bool, to: &mut Vec<u8>) -> Option<usize> {
        let stride = self.width * 4;
        assert!(
            picture.len() >= stride * self.height,
            "the picture is too small"
        );
        let pack = if has_alpha {
            VMX_EncodeBGRA
        } else {
            VMX_EncodeBGRX
        };
        let start = to.len();
        let room = stride * self.height + 65536;
        to.resize(start + room, 0);
        let codec = self.codec.as_ptr();
        // SAFETY: The picture has all rows of its size, and is only read. The
        // codec is told how much room there is.
        let (length, preview) = unsafe {
            if pack(codec, picture.as_ptr().cast_mut(), stride as c_int, 0) != 0 {
                to.truncate(start);
                return None;
            }
            let length = VMX_SaveTo(codec, to[start..].as_mut_ptr(), room as c_int);
            (length, VMX_GetEncodedPreviewLength(codec))
        };
        let length = usize::try_from(length).unwrap_or(0).min(room);
        to.truncate(start + length);
        (length > 0).then(|| usize::try_from(preview).unwrap_or(0).min(length))
    }

    /// Unpacks a picture into blue, green, red and alpha.
    pub fn unpack_bgra(&mut self, packed: &mut [u8]) -> Option<Vec<u8>> {
        self.unpack(packed, self.width * 4, VMX_DecodeBGRA)
    }

    /// Unpacks a picture into UYVY: two pixels in four bytes.
    pub fn unpack_uyvy(&mut self, packed: &mut [u8]) -> Option<Vec<u8>> {
        self.unpack(packed, self.width * 2, VMX_DecodeUYVY)
    }

    fn unpack(&mut self, packed: &mut [u8], stride: usize, unpack: Use) -> Option<Vec<u8>> {
        let mut picture = vec![0; stride * self.height];
        let length = c_int::try_from(packed.len()).ok()?;
        // SAFETY: The codec checks the lengths in the packed picture against
        // the whole one, and the rows it writes fit.
        let went_well = unsafe {
            VMX_LoadFrom(self.codec.as_ptr(), packed.as_mut_ptr(), length) == 0
                && unpack(self.codec.as_ptr(), picture.as_mut_ptr(), stride as c_int) == 0
        };
        went_well.then_some(picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Vec<u8> {
        (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let left = x < width / 2;
                let top = y < height / 2;
                [
                    if left { 200 } else { 30 },
                    if top { 180 } else { 60 },
                    90,
                    if left { 255 } else { 128 },
                ]
            })
            .collect()
    }

    fn is_close(a: &[u8], b: &[u8]) -> bool {
        let far = a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 12);
        a.len() == b.len() && far.count() * 50 < a.len()
    }

    #[test]
    fn pictures_come_back() {
        // Usual sizes, and ones that nothing divides.
        for (width, height) in [(1280, 720), (1366, 768), (322, 203), (16, 16), (1080, 1920)] {
            let mut codec = Codec::new(width, height, Quality::High, 709).unwrap();
            let sent = picture(width as usize, height as usize);
            let mut packed = vec![7; 48];
            let preview = codec.pack(&sent, true, &mut packed).unwrap();
            assert_eq!(packed[..48], [7; 48]);
            assert!(preview > 0 && packed.len() - 48 < sent.len());
            let got = codec.unpack_bgra(&mut packed[48..]).unwrap();
            assert!(is_close(&sent, &got), "{width} by {height}");
            let got = codec.unpack_uyvy(&mut packed[48..]).unwrap();
            assert_eq!(got.len(), sent.len() / 2);
        }
    }

    #[test]
    fn broken_pictures_do_no_harm() {
        let mut codec = Codec::new(320, 180, Quality::Medium, 0).unwrap();
        let mut packed = Vec::new();
        codec.pack(&picture(320, 180), true, &mut packed).unwrap();
        assert!(codec.unpack_bgra(&mut []).is_none());
        for cut in (1..packed.len()).step_by(7) {
            codec.unpack_bgra(&mut packed[..cut].to_vec());
        }
        let mut seed = 1u32;
        for _ in 0..1000 {
            let mut broken = packed.clone();
            for _ in 0..4 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = seed as usize % broken.len();
                broken[at] = (seed >> 24) as u8;
            }
            codec.unpack_bgra(&mut broken);
        }
    }

    #[test]
    fn sizes_it_cannot_do() {
        assert!(Codec::new(321, 200, Quality::Low, 0).is_none());
        assert!(Codec::new(8, 8, Quality::Low, 0).is_none());
        assert!(Codec::new(9000, 100, Quality::Low, 0).is_none());
    }
}
