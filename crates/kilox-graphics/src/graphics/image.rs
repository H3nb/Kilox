// SPDX-License-Identifier: MPL-2.0
//! Owned image pixels with an enforced mutable/immutable drawing boundary.
//! Guest object identity and session checkpoint encoding remain separate.

use super::{
    read_rgb, read_rgb_with, validate_region, Graphics, GraphicsError, GraphicsState,
    ImageTransform, Region, RgbLayout,
};
use crate::surface::{pixel_count, Surface, SurfaceAlpha, SurfaceError};

mod encoded_decode;
mod png_decode;
pub use png_decode::{PngDecodeError, MAX_ENCODED_PNG_BYTES};

#[derive(Debug, Clone)]
pub struct RasterImage {
    surface: Surface,
    mutable: bool,
    version: u64,
}

impl PartialEq for RasterImage {
    fn eq(&self, other: &Self) -> bool {
        self.mutable == other.mutable && self.surface == other.surface
    }
}

impl Eq for RasterImage {}

#[derive(Debug)]
pub enum ImageRegionCopyError {
    InvalidRegion,
    Surface(SurfaceError),
}

impl RasterImage {
    /// MIDP mutable image initialization: white and fully opaque.
    pub fn new_mutable(width: u32, height: u32) -> Result<Self, SurfaceError> {
        Self::new_nokia_argb(width, height, 0xffff_ffff)
    }

    /// Nokia DirectUtils.createImage(width, height, ARGBcolor) initialization.
    pub fn new_nokia_argb(width: u32, height: u32, argb: u32) -> Result<Self, SurfaceError> {
        Ok(Self {
            surface: Surface::new(width, height, argb)?,
            mutable: true,
            version: 0,
        })
    }

    /// Copies the required prefix of RGB/ARGB data into an immutable image.
    /// Source and destination lifetimes are independent; extra words are ignored.
    pub fn from_rgb(
        width: u32,
        height: u32,
        data: &[u32],
        process_alpha: bool,
    ) -> Result<Self, SurfaceError> {
        Self::from_rgb_words(width, height, data, process_alpha, |word| word)
    }

    pub fn from_rgb_int(
        width: u32,
        height: u32,
        data: &[i32],
        process_alpha: bool,
    ) -> Result<Self, SurfaceError> {
        Self::from_rgb_words(width, height, data, process_alpha, |word| word as u32)
    }

    fn from_rgb_words<T: Copy>(
        width: u32,
        height: u32,
        data: &[T],
        process_alpha: bool,
        decode: impl Fn(T) -> u32,
    ) -> Result<Self, SurfaceError> {
        let count = pixel_count(width, height)?;
        if data.len() < count {
            return Err(SurfaceError::InvalidPixelCount);
        }
        let mut surface = Surface::new(width, height, 0)?;
        if process_alpha {
            let mut has_zero = false;
            let mut has_partial = false;
            for (pixel, source) in surface.pixels_mut().iter_mut().zip(&data[..count]) {
                let value = decode(*source);
                let a = value >> 24;
                if a == 0 {
                    has_zero = true;
                } else if a < 255 {
                    has_partial = true;
                }
                *pixel = value;
            }
            surface.set_alpha_class(if has_partial {
                SurfaceAlpha::Translucent
            } else if has_zero {
                SurfaceAlpha::BinaryAlpha
            } else {
                SurfaceAlpha::Opaque
            });
        } else {
            for (pixel, source) in surface.pixels_mut().iter_mut().zip(&data[..count]) {
                *pixel = decode(*source) | 0xff00_0000;
            }
            surface.set_alpha_class(SurfaceAlpha::Opaque);
        }
        Ok(Self {
            surface,
            mutable: false,
            version: 0,
        })
    }

    /// Adopts validated pixels; guest-profile policy is checked by the codec.
    pub fn from_surface(surface: Surface, mutable: bool) -> Self {
        Self {
            surface,
            mutable,
            version: 0,
        }
    }

    pub fn is_mutable(&self) -> bool {
        self.mutable
    }

    /// Converts an owned image (e.g. decoded for Nokia `DirectUtils.createImage`)
    /// into a mutable image without cloning its pixel buffer.
    pub fn into_mutable(mut self) -> Self {
        self.mutable = true;
        self
    }

    /// Monotonic mutation counter for O(1) texture cache validation in 3D/GPU backends.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// Immutable access permits drawing this image as a source without exposing
    /// a way to bypass its destination mutability rule.
    pub fn surface(&self) -> &Surface {
        &self.surface
    }

    /// Mutable attachment for rendering APIs that write pixels directly.
    pub fn render_surface(&mut self) -> Option<&mut Surface> {
        if !self.mutable {
            return None;
        }
        self.bump_version();
        Some(&mut self.surface)
    }

    /// The caller retains each GraphicsState for later calls. A new call to the
    /// guest getGraphics factory must create fresh state for this same target.
    pub fn bind_graphics<'a>(
        &'a mut self,
        state: &'a mut GraphicsState,
    ) -> Result<Graphics<'a>, GraphicsError> {
        if !self.mutable {
            return Err(GraphicsError::ImmutableImage);
        }
        self.version = self.version.wrapping_add(1);
        Graphics::bind_image(&mut self.surface, state)
    }

    /// An independent immutable pixel snapshot; subsequent source drawing cannot
    /// change it. This does not preserve or clone a guest object identity.
    pub fn immutable_copy(&self) -> Result<Self, SurfaceError> {
        let (width, height) = self.surface.dimensions();
        let alpha_class = self.surface.alpha_class();
        let mut surface = Surface::new(width, height, 0)?;
        surface.pixels_mut().copy_from_slice(self.surface.pixels());
        surface.set_alpha_class(alpha_class);
        Ok(Self {
            surface,
            mutable: false,
            version: 0,
        })
    }

    pub fn region_dimensions(
        &self,
        region: Region,
        transform: ImageTransform,
    ) -> Result<(u32, u32), GraphicsError> {
        if region.width <= 0 || region.height <= 0 {
            return Err(GraphicsError::InvalidRegion);
        }
        validate_region(&self.surface, region)?;
        Ok(transform.dimensions(region.width as u32, region.height as u32))
    }

    pub fn immutable_region_copy(
        &self,
        region: Region,
        transform: ImageTransform,
    ) -> Result<Self, ImageRegionCopyError> {
        let (width, height) = self
            .region_dimensions(region, transform)
            .map_err(|_| ImageRegionCopyError::InvalidRegion)?;
        let mut surface = Surface::new(width, height, 0).map_err(ImageRegionCopyError::Surface)?;
        let source_stride = self.surface.dimensions().0 as usize;
        let target_stride = width as usize;
        let source = self.surface.pixels();
        let target = surface.pixels_mut();
        let mut has_zero = false;
        let mut has_partial = false;
        for y in 0..height {
            for x in 0..width {
                let (source_x, source_y) =
                    transform.source_pixel(x, y, region.width as u32, region.height as u32);
                let source_index = (region.y as usize + source_y as usize) * source_stride
                    + region.x as usize
                    + source_x as usize;
                let value = source[source_index];
                let a = value >> 24;
                if a == 0 {
                    has_zero = true;
                } else if a < 255 {
                    has_partial = true;
                }
                target[y as usize * target_stride + x as usize] = value;
            }
        }
        surface.set_alpha_class(if has_partial {
            SurfaceAlpha::Translucent
        } else if has_zero {
            SurfaceAlpha::BinaryAlpha
        } else {
            SurfaceAlpha::Opaque
        });
        Ok(Self {
            surface,
            mutable: false,
            version: 0,
        })
    }

    pub fn read_rgb(
        &self,
        data: &mut [u32],
        layout: RgbLayout,
        region: Region,
    ) -> Result<(), GraphicsError> {
        read_rgb(&self.surface, data, layout, region)
    }

    pub fn read_rgb_int(
        &self,
        data: &mut [i32],
        layout: RgbLayout,
        region: Region,
    ) -> Result<(), GraphicsError> {
        read_rgb_with(
            &self.surface,
            data,
            layout,
            region,
            |destination, source| {
                for (pixel, word) in destination.iter_mut().zip(source) {
                    *pixel = *word as i32;
                }
            },
        )
    }
}

#[cfg(test)]
mod tests;
