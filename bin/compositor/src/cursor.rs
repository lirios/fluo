// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Images for named cursors, from the XCursor theme.
//!
//! Nested, the host draws named cursors. On a console Fluo draws them itself.

use std::{collections::HashMap, fs};

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    input::pointer::CursorIcon,
    utils::{Logical, Point, Size, Transform},
};
use xcursor::{CursorTheme, parser::parse_xcursor};

const DEFAULT_THEME: &str = "default";
const DEFAULT_SIZE: u32 = 24;

/// A cursor image and the point of it that is the pointer's location.
#[derive(Clone)]
pub(crate) struct CursorImage {
    pub(crate) buffer: MemoryRenderBuffer,
    pub(crate) hotspot: Point<f64, Logical>,
    pub(crate) size: Size<i32, Logical>,
}

/// The cursor theme, and the images loaded from it so far.
pub(crate) struct Cursors {
    theme: CursorTheme,
    size: u32,
    /// By cursor and scale of the output
    images: HashMap<(CursorIcon, i32), CursorImage>,
}

impl Cursors {
    /// The theme and size named by `XCURSOR_THEME` and `XCURSOR_SIZE`.
    pub(crate) fn from_env() -> Self {
        let theme = std::env::var("XCURSOR_THEME")
            .ok()
            .filter(|theme| !theme.is_empty())
            .unwrap_or_else(|| DEFAULT_THEME.into());
        let size = std::env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .filter(|size| *size > 0)
            .unwrap_or(DEFAULT_SIZE);
        Self {
            theme: CursorTheme::load(&theme),
            size,
            images: HashMap::new(),
        }
    }

    /// The image of a cursor, or of the default one when the theme lacks it,
    /// or else a plain arrow, for an output of this scale.
    pub(crate) fn image(&mut self, icon: CursorIcon, scale: i32) -> CursorImage {
        if let Some(image) = self.images.get(&(icon, scale)) {
            return image.clone();
        }
        let image = match self.load(icon, scale) {
            Some(image) => image,
            None if icon != CursorIcon::Default => self.image(CursorIcon::Default, scale),
            None => {
                eprintln!("The cursor theme has no default cursor: drawing an arrow");
                arrow(self.size)
            }
        };
        self.images.insert((icon, scale), image.clone());
        image
    }

    fn load(&self, icon: CursorIcon, scale: i32) -> Option<CursorImage> {
        std::iter::once(icon.name())
            .chain(icon.alt_names().iter().copied())
            .find_map(|name| {
                let images = parse_xcursor(&fs::read(self.theme.load_icon(name)?).ok()?)?;
                // Animated cursors show their first frame
                let sizes: Vec<_> = images.iter().map(|image| image.size).collect();
                let (index, scale) = choose_size(&sizes, self.size, scale)?;
                let image = &images[index];
                let (width, height) = (image.width as i32, image.height as i32);
                Some(CursorImage {
                    // Each pixel is a little-endian ARGB word
                    buffer: MemoryRenderBuffer::from_slice(
                        &image.pixels_rgba,
                        Fourcc::Argb8888,
                        (width, height),
                        scale,
                        Transform::Normal,
                        None,
                    ),
                    hotspot: Point::from((f64::from(image.xhot), f64::from(image.yhot)))
                        .downscale(f64::from(scale)),
                    size: (width / scale, height / scale).into(),
                })
            })
    }
}

/// Which of the sizes a cursor comes in to use, and the scale to draw it at.
/// Without one that is about right for the scale, the usual one is enlarged.
fn choose_size(sizes: &[u32], size: u32, scale: i32) -> Option<(usize, i32)> {
    let nearest = |wanted: u32| {
        sizes
            .iter()
            .enumerate()
            .min_by_key(|(_, size)| size.abs_diff(wanted))
            .map(|(index, _)| index)
    };
    let wanted = size * scale.max(1) as u32;
    let index = nearest(wanted)?;
    if sizes[index].abs_diff(wanted) <= wanted / 4 {
        Some((index, scale.max(1)))
    } else {
        Some((nearest(size)?, 1))
    }
}

/// The pixels of a white arrow with a black outline, pointing at the top left
/// corner, as little-endian ARGB words.
fn arrow_pixels(size: u32) -> Vec<u8> {
    let size = size.max(8) as usize;
    let height = size * 2 / 3;
    let width_at = |y: usize| y * 2 / 3 + 1;
    let mut pixels = vec![0; size * size * 4];
    for y in 0..height {
        let width = width_at(y);
        for x in 0..width {
            let edge = x == 0 || x + 1 == width || y + 1 == height;
            let shade = if edge { 0x00 } else { 0xff };
            let at = (y * size + x) * 4;
            pixels[at..at + 4].copy_from_slice(&[shade, shade, shade, 0xff]);
        }
    }
    pixels
}

fn arrow(size: u32) -> CursorImage {
    let side = size.max(8) as i32;
    CursorImage {
        buffer: MemoryRenderBuffer::from_slice(
            &arrow_pixels(size),
            Fourcc::Argb8888,
            (side, side),
            1,
            Transform::Normal,
            None,
        ),
        hotspot: (0.0, 0.0).into(),
        size: (side, side).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixels: &[u8], size: usize, x: usize, y: usize) -> [u8; 4] {
        let at = (y * size + x) * 4;
        pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn larger_cursors_are_used_for_larger_scales() {
        assert_eq!(choose_size(&[24, 32, 48, 64], 24, 1), Some((0, 1)));
        assert_eq!(choose_size(&[24, 32, 48, 64], 24, 2), Some((2, 2)));
        // Too small to stand for one twice the size
        assert_eq!(choose_size(&[24, 32], 24, 2), Some((0, 1)));
        assert_eq!(choose_size(&[], 24, 1), None);
    }

    #[test]
    fn the_arrow_points_at_its_hotspot() {
        let pixels = arrow_pixels(24);
        assert_eq!(pixels.len(), 24 * 24 * 4);
        // Outlined, filled, and transparent around it
        assert_eq!(pixel(&pixels, 24, 0, 0), [0, 0, 0, 0xff]);
        assert_eq!(pixel(&pixels, 24, 3, 10), [0xff, 0xff, 0xff, 0xff]);
        assert_eq!(pixel(&pixels, 24, 20, 2), [0, 0, 0, 0]);
        assert_eq!(pixel(&pixels, 24, 0, 23), [0, 0, 0, 0]);
        assert_eq!(arrow(24).hotspot, Point::from((0.0, 0.0)));
    }

    #[test]
    fn tiny_sizes_still_draw_an_arrow() {
        assert_eq!(arrow_pixels(1).len(), 8 * 8 * 4);
    }
}
