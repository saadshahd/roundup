//! Kitty graphics: image storage of the active screen and its placements.

use std::marker::PhantomData;
use std::ptr;

use ghostty_vt_sys as ffi;

use crate::types::{Error, result};

/// Pixel format of a stored image.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImageFormat {
    Rgb,
    Rgba,
    GrayAlpha,
    Gray,
}

/// The image storage of the active screen.
///
/// Borrowed from a [`crate::Terminal`]: valid until the next mutating call,
/// which the lifetime enforces.
pub struct KittyGraphicsRef<'t> {
    pub(crate) raw: ffi::GhosttyKittyGraphics,
    pub(crate) _t: PhantomData<&'t mut crate::Terminal>,
}

/// A stored image, copied out of the terminal.
#[derive(Clone, Debug)]
pub struct KittyImage {
    pub id: u32,
    pub number: u32,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    /// Changes whenever the image's pixels may have changed.
    pub generation: u64,
    /// The decoded pixels, or `None` when they have not fully arrived.
    pub pixels: Option<Vec<u8>>,
}

/// A placement of an image in the storage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KittyPlacement {
    pub image_id: u32,
    pub placement_id: u32,
    pub is_virtual: bool,
    pub x_offset: u32,
    pub y_offset: u32,
    pub source_x: u32,
    pub source_y: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub columns: u32,
    pub rows: u32,
    pub z: i32,
}

impl<'t> KittyGraphicsRef<'t> {
    /// Changes whenever a program sends, replaces, places or deletes an
    /// image; 0 when the storage is empty.
    pub fn generation(&self) -> Result<u64, Error> {
        let mut v: u64 = 0;
        // SAFETY: `out` points to a u64, the documented output type.
        result(unsafe {
            ffi::ghostty_kitty_graphics_get(
                self.raw,
                ffi::GHOSTTY_KITTY_GRAPHICS_DATA_GENERATION,
                (&mut v as *mut u64).cast(),
            )
        })?;
        Ok(v)
    }

    /// Look up an image by ID, copied out of the terminal.
    pub fn image(&self, id: u32) -> Option<KittyImage> {
        // SAFETY: the graphics handle is a valid borrowed storage pointer.
        let raw = ffi::ghostty_kitty_graphics_image(self.raw, id);
        if raw.is_null() {
            return None;
        }
        let width = image_u32(raw, ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_WIDTH)?;
        let height = image_u32(raw, ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_HEIGHT)?;
        Some(KittyImage {
            id: image_u32(raw, ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_ID).unwrap_or(0),
            number: image_u32(raw, ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_NUMBER).unwrap_or(0),
            width,
            height,
            format: image_format(raw),
            generation: image_u64(raw, ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_GENERATION),
            pixels: image_pixels(raw, width, height),
        })
    }

    /// Every placement in the storage, in storage order. Drawing order is
    /// the renderer's job (see [`crate::RenderState::images`]).
    pub fn placements(&self) -> Result<Vec<KittyPlacement>, Error> {
        let mut iter: ffi::GhosttyKittyGraphicsPlacementIterator = ptr::null_mut();
        // SAFETY: `out_iterator` is a valid iterator slot.
        result(unsafe {
            ffi::ghostty_kitty_graphics_placement_iterator_new(ptr::null(), &mut iter)
        })?;
        // SAFETY: the storage pointer is valid for the duration of this borrow.
        result(unsafe {
            ffi::ghostty_kitty_graphics_get(
                self.raw,
                ffi::GHOSTTY_KITTY_GRAPHICS_DATA_PLACEMENT_ITERATOR,
                (&mut iter as *mut ffi::GhosttyKittyGraphicsPlacementIterator).cast(),
            )
        })
        .inspect_err(|_| {
            // SAFETY: the iterator was created above.
            unsafe { ffi::ghostty_kitty_graphics_placement_iterator_free(iter) };
        })?;

        let mut out = Vec::new();
        // SAFETY: the iterator is populated.
        while ffi::ghostty_kitty_graphics_placement_next(iter) {
            out.push(KittyPlacement {
                image_id: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IMAGE_ID),
                placement_id: place_u32(
                    iter,
                    ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_PLACEMENT_ID,
                ),
                is_virtual: place_bool(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_IS_VIRTUAL),
                x_offset: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_X_OFFSET),
                y_offset: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Y_OFFSET),
                source_x: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_SOURCE_X),
                source_y: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_SOURCE_Y),
                source_width: place_u32(
                    iter,
                    ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_SOURCE_WIDTH,
                ),
                source_height: place_u32(
                    iter,
                    ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_SOURCE_HEIGHT,
                ),
                columns: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_COLUMNS),
                rows: place_u32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_ROWS),
                z: place_i32(iter, ffi::GHOSTTY_KITTY_GRAPHICS_PLACEMENT_DATA_Z),
            });
        }
        // SAFETY: the iterator is live exactly once here.
        unsafe { ffi::ghostty_kitty_graphics_placement_iterator_free(iter) };
        Ok(out)
    }
}

fn image_u32(
    raw: ffi::GhosttyKittyGraphicsImage,
    data: ffi::GhosttyKittyGraphicsImageData,
) -> Option<u32> {
    let mut v: u32 = 0;
    // SAFETY: `out` points to a u32, the documented output type.
    (unsafe { ffi::ghostty_kitty_graphics_image_get(raw, data, (&mut v as *mut u32).cast()) }
        == ffi::GHOSTTY_SUCCESS)
        .then_some(v)
}

fn image_u64(raw: ffi::GhosttyKittyGraphicsImage, data: ffi::GhosttyKittyGraphicsImageData) -> u64 {
    let mut v: u64 = 0;
    // SAFETY: `out` points to a u64, the documented output type.
    result(unsafe {
        ffi::ghostty_kitty_graphics_image_get(raw, data, (&mut v as *mut u64).cast())
    })
    .ok();
    v
}

fn image_format(raw: ffi::GhosttyKittyGraphicsImage) -> ImageFormat {
    let mut v: ffi::GhosttyKittyImageFormat = 0;
    // SAFETY: `out` points to the enum output type.
    result(unsafe {
        ffi::ghostty_kitty_graphics_image_get(
            raw,
            ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_FORMAT,
            (&mut v as *mut i32).cast(),
        )
    })
    .ok();
    match v {
        ffi::GHOSTTY_KITTY_IMAGE_FORMAT_RGBA => ImageFormat::Rgba,
        ffi::GHOSTTY_KITTY_IMAGE_FORMAT_GRAY_ALPHA => ImageFormat::GrayAlpha,
        ffi::GHOSTTY_KITTY_IMAGE_FORMAT_GRAY => ImageFormat::Gray,
        _ => ImageFormat::Rgb,
    }
}

/// Bytes per pixel for a stored image format; PNG is never stored.
fn bytes_per_pixel(format: ImageFormat) -> usize {
    match format {
        ImageFormat::Rgb => 3,
        ImageFormat::Rgba => 4,
        ImageFormat::GrayAlpha => 2,
        ImageFormat::Gray => 1,
    }
}

fn image_pixels(raw: ffi::GhosttyKittyGraphicsImage, width: u32, height: u32) -> Option<Vec<u8>> {
    let mut raw_pixels = ffi::GhosttyString {
        ptr: ptr::null(),
        len: 0,
    };
    // SAFETY: `out` points to a GhosttyString, the documented output type.
    match unsafe {
        ffi::ghostty_kitty_graphics_image_get(
            raw,
            ffi::GHOSTTY_KITTY_GRAPHICS_IMAGE_DATA_PIXELS,
            (&mut raw_pixels as *mut ffi::GhosttyString).cast(),
        )
    } {
        ffi::GHOSTTY_SUCCESS if !raw_pixels.ptr.is_null() => {
            let expected = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
            let expected = expected.checked_mul(bytes_per_pixel(image_format(raw)))?;
            if expected != raw_pixels.len {
                return None;
            }
            // SAFETY: the string is borrowed from the terminal and valid now.
            let bytes = unsafe { std::slice::from_raw_parts(raw_pixels.ptr, raw_pixels.len) };
            Some(bytes.to_vec())
        }
        _ => None,
    }
}

fn place_u32(
    iter: ffi::GhosttyKittyGraphicsPlacementIterator,
    data: ffi::GhosttyKittyGraphicsPlacementData,
) -> u32 {
    let mut v: u32 = 0;
    // SAFETY: `out` points to a u32, the documented output type.
    result(unsafe {
        ffi::ghostty_kitty_graphics_placement_get(iter, data, (&mut v as *mut u32).cast())
    })
    .ok();
    v
}

fn place_i32(
    iter: ffi::GhosttyKittyGraphicsPlacementIterator,
    data: ffi::GhosttyKittyGraphicsPlacementData,
) -> i32 {
    let mut v: i32 = 0;
    // SAFETY: `out` points to an i32, the documented output type.
    result(unsafe {
        ffi::ghostty_kitty_graphics_placement_get(iter, data, (&mut v as *mut i32).cast())
    })
    .ok();
    v
}

fn place_bool(
    iter: ffi::GhosttyKittyGraphicsPlacementIterator,
    data: ffi::GhosttyKittyGraphicsPlacementData,
) -> bool {
    let mut v: bool = false;
    // SAFETY: `out` points to a bool, the documented output type.
    result(unsafe {
        ffi::ghostty_kitty_graphics_placement_get(iter, data, (&mut v as *mut bool).cast())
    })
    .ok();
    v
}
