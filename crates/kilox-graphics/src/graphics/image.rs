// SPDX-License-Identifier: GPL-3.0-only
//! Owned image pixels with an enforced mutable/immutable drawing boundary.
//! Guest object identity and session checkpoint encoding remain separate.

use super::{
    read_rgb, read_rgb_with, validate_region, Graphics, GraphicsError, GraphicsState,
    ImageTransform, Region, RgbLayout,
};
use crate::surface::{pixel_count, Surface, SurfaceError};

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
        for (pixel, source) in surface.pixels_mut().iter_mut().zip(&data[..count]) {
            let source = decode(*source);
            *pixel = if process_alpha {
                source
            } else {
                source | 0xff00_0000
            };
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
        let mut surface = Surface::new(width, height, 0)?;
        surface.pixels_mut().copy_from_slice(self.surface.pixels());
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
        for y in 0..height {
            for x in 0..width {
                let (source_x, source_y) =
                    transform.source_pixel(x, y, region.width as u32, region.height as u32);
                let source_index = (region.y as usize + source_y as usize) * source_stride
                    + region.x as usize
                    + source_x as usize;
                target[y as usize * target_stride + x as usize] = source[source_index];
            }
        }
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
mod tests {
    use super::*;
    use crate::surface::Point;

    #[test]
    fn mutable_image_tracks_version_bumps_without_breaking_pixel_equality() {
        let mut img = RasterImage::new_mutable(4, 4).unwrap();
        assert_eq!(img.version(), 0);
        let mut state = GraphicsState::new(img.surface());
        state.set_color(0x112233);
        img.bind_graphics(&mut state)
            .unwrap()
            .fill_rect(region(2, 2));
        assert_eq!(img.version(), 1);
        let snapshot = RasterImage::from_surface(img.surface().clone(), true);
        assert_eq!(snapshot.version(), 0);
        assert_eq!(img, snapshot);
    }

    fn region(width: i32, height: i32) -> Region {
        Region {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    #[test]
    fn signed_rgb_preserves_argb_bits_and_matches_unsigned_readback() {
        let words = [i32::MIN, -1, 0x0012_3456, 0x7f01_0203, i32::MAX];
        let unsigned = words.map(|word| word as u32);
        let signed = RasterImage::from_rgb_int(2, 2, &words, true).unwrap();
        assert_eq!(
            signed,
            RasterImage::from_rgb(2, 2, &unsigned, true).unwrap()
        );
        let mut actual = [-91; 6];
        let mut expected = [(-91i32) as u32; 6];
        let layout = RgbLayout {
            offset: 3,
            scanlength: -2,
        };
        signed
            .read_rgb_int(&mut actual, layout, region(2, 2))
            .unwrap();
        signed
            .read_rgb(&mut expected, layout, region(2, 2))
            .unwrap();
        assert_eq!(actual, [-91, words[2], words[3], words[0], words[1], -91]);
        assert_eq!(actual.map(|word| word as u32), expected);
        let opaque = RasterImage::from_rgb_int(2, 2, &words, false).unwrap();
        assert_eq!(
            opaque.surface().pixels(),
            &[0xff00_0000, 0xffff_ffff, 0xff12_3456, 0xff01_0203]
        );
        assert_eq!(
            RasterImage::from_rgb_int(2, 3, &words, true),
            Err(SurfaceError::InvalidPixelCount)
        );
    }

    #[test]
    fn signed_readback_validates_all_rows_and_empty_regions_before_writing() {
        let image = RasterImage::from_rgb_int(2, 2, &[1, 2, 3, 4], true).unwrap();
        let mut output = [-17; 3];
        for (layout, area, error) in [
            (
                RgbLayout {
                    offset: 0,
                    scanlength: 2,
                },
                region(2, 2),
                GraphicsError::ArrayBounds,
            ),
            (
                RgbLayout {
                    offset: 0,
                    scanlength: -2,
                },
                region(2, 2),
                GraphicsError::ArrayBounds,
            ),
            (
                RgbLayout {
                    offset: 0,
                    scanlength: i32::MIN,
                },
                region(2, 2),
                GraphicsError::ArrayBounds,
            ),
            (
                RgbLayout {
                    offset: 0,
                    scanlength: 0,
                },
                region(2, 0),
                GraphicsError::InvalidScanlength,
            ),
            (
                RgbLayout {
                    offset: 0,
                    scanlength: 3,
                },
                region(3, 1),
                GraphicsError::InvalidRegion,
            ),
        ] {
            assert_eq!(image.read_rgb_int(&mut output, layout, area), Err(error));
            assert_eq!(output, [-17; 3]);
        }
        image
            .read_rgb_int(
                &mut [],
                RgbLayout {
                    offset: i32::MIN,
                    scanlength: 2,
                },
                region(2, 0),
            )
            .unwrap();
        image
            .read_rgb_int(
                &mut [],
                RgbLayout {
                    offset: i32::MIN,
                    scanlength: 0,
                },
                region(0, 2),
            )
            .unwrap();
    }

    #[test]
    fn adopted_surface_and_image_clones_keep_independent_pixels_and_mutability() {
        let surface = Surface::new(2, 1, 0x0012_3456).unwrap();
        let original_surface = surface.clone();
        let mut image = RasterImage::from_surface(surface, true);
        let original_image = image.clone();
        let mut state = GraphicsState::new(image.surface());
        state.set_color(0x00ff_0000);
        image.bind_graphics(&mut state).unwrap().fill_rect(Region {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        });
        assert_eq!(image.surface().pixels(), &[0xffff_0000, 0x0012_3456]);
        assert!(original_image.is_mutable());
        assert_eq!(original_image.surface().pixels(), &[0x0012_3456; 2]);
        assert_eq!(original_surface.pixels(), &[0x0012_3456; 2]);
        let immutable = RasterImage::from_surface(original_surface, false);
        let mut cloned = immutable.clone();
        assert!(!cloned.is_mutable());
        assert!(matches!(
            cloned.bind_graphics(&mut state),
            Err(GraphicsError::ImmutableImage)
        ));
        assert_eq!(cloned, immutable);
        assert_eq!(state.translation(), Point { x: 0, y: 0 });
    }
}
