// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Material Design 3 painting of server-side decorations.
//!
//! Colors are the M3 baseline dark scheme, the same values as Fluid's tokens.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use pango::{EllipsizeMode, FontDescription, Weight};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::element::{memory::MemoryRenderBuffer, solid::SolidColorBuffer},
    },
    utils::{Size, Transform},
};

use super::frame::{BORDER, BUTTON_WIDTH, Button, TITLEBAR_HEIGHT};

type Rgb = [u8; 3];

const SURFACE_CONTAINER: Rgb = [33, 31, 38];
const SURFACE_CONTAINER_HIGH: Rgb = [43, 41, 48];
const ON_SURFACE: Rgb = [230, 224, 233];
const ON_SURFACE_VARIANT: Rgb = [202, 196, 208];
const OUTLINE_VARIANT: Rgb = [73, 69, 79];

// M3 state layer opacities
const HOVER_LAYER: f64 = 0.08;
const PRESSED_LAYER: f64 = 0.10;

/// M3 medium shape.
const CORNER_RADIUS: f64 = 12.0;
const STATE_LAYER_RADIUS: f64 = 16.0;
const TITLE_PADDING: i32 = 16;
// M3 title small, with the typeface that Fluid uses
const TITLE_FONT: &str = "Roboto, Noto Sans, Sans";
const TITLE_SIZE: i32 = 14;

/// Everything that changes how a titlebar looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Appearance {
    /// Width of the whole frame, borders included.
    pub(crate) width: i32,
    /// How many pixels to paint for each logical one.
    pub(crate) scale: i32,
    pub(crate) title: String,
    pub(crate) active: bool,
    /// Maximized and tiled windows touch the screen edges and have square corners.
    pub(crate) rounded: bool,
    pub(crate) maximized: bool,
    pub(crate) hovered: Option<Button>,
    pub(crate) pressed: Option<Button>,
}

/// Cached render buffers of one window's decorations.
pub(crate) struct Decoration {
    appearance: Appearance,
    /// The titlebar with the frame's top outline.
    pub(crate) titlebar: MemoryRenderBuffer,
    /// Left, right and bottom outlines.
    pub(crate) borders: [SolidColorBuffer; 3],
}

impl Decoration {
    /// Repaint `current` if the appearance or the frame height changed.
    pub(crate) fn update(current: &mut Option<Decoration>, appearance: Appearance, height: i32) {
        let [r, g, b] = OUTLINE_VARIANT.map(|channel| channel as f32 / 255.0);
        let color = [r, g, b, 1.0];
        let side: Size<i32, _> = (BORDER, (height - 2 * BORDER - TITLEBAR_HEIGHT).max(0)).into();
        let bottom: Size<i32, _> = (appearance.width, BORDER).into();
        let sizes = [side, side, bottom];

        if let Some(decoration) = current {
            for (border, size) in decoration.borders.iter_mut().zip(sizes) {
                border.update(size, color);
            }
            if decoration.appearance == appearance {
                return;
            }
        }
        match titlebar(&appearance) {
            Ok(titlebar) => {
                let borders = current.take().map_or_else(
                    || sizes.map(|size| SolidColorBuffer::new(size, color)),
                    |decoration| decoration.borders,
                );
                *current = Some(Decoration {
                    appearance,
                    titlebar,
                    borders,
                });
            }
            Err(error) => eprintln!("Could not paint titlebar: {error}"),
        }
    }
}

fn titlebar(appearance: &Appearance) -> Result<MemoryRenderBuffer, Box<dyn std::error::Error>> {
    let mut surface = paint(appearance)?;
    let size = (surface.width(), surface.height());
    // Cairo's ARgb32 is premultiplied, like the Argb8888 the renderer expects
    let data = surface.data()?;
    Ok(MemoryRenderBuffer::from_slice(
        &data,
        Fourcc::Argb8888,
        size,
        appearance.scale.max(1),
        Transform::Normal,
        None,
    ))
}

fn set_color(context: &cairo::Context, color: Rgb, alpha: f64) {
    let [r, g, b] = color.map(|channel| channel as f64 / 255.0);
    context.set_source_rgba(r, g, b, alpha);
}

/// Path along the top and sides of the frame, `inset` pixels inside its edge.
fn outline(context: &cairo::Context, width: f64, height: f64, radius: f64, inset: f64) {
    let radius = (radius - inset).max(0.0);
    let (left, top, right) = (inset, inset, width - inset);
    context.new_path();
    context.move_to(left, height);
    context.arc(left + radius, top + radius, radius, PI, PI + FRAC_PI_2);
    context.arc(right - radius, top + radius, radius, -FRAC_PI_2, 0.0);
    context.line_to(right, height);
}

/// Material Symbols style window control, centered on the origin.
fn icon(context: &cairo::Context, button: Button, maximized: bool) {
    context.set_line_width(1.6);
    context.set_line_cap(cairo::LineCap::Round);
    context.set_line_join(cairo::LineJoin::Round);
    match button {
        Button::Minimize => {
            context.move_to(-5.0, 0.0);
            context.line_to(5.0, 0.0);
        }
        Button::Close => {
            context.move_to(-4.5, -4.5);
            context.line_to(4.5, 4.5);
            context.move_to(-4.5, 4.5);
            context.line_to(4.5, -4.5);
        }
        // Two overlapping squares to restore
        Button::Maximize if maximized => {
            context.rectangle(-5.0, -2.0, 7.0, 7.0);
            context.move_to(-2.0, -5.0);
            context.line_to(5.0, -5.0);
            context.line_to(5.0, 2.0);
        }
        Button::Maximize => context.rectangle(-5.0, -5.0, 10.0, 10.0),
    }
}

/// Draw the title, ellipsized before the buttons.
fn title(context: &cairo::Context, appearance: &Appearance) -> Result<(), cairo::Error> {
    let available = appearance.width - 3 * BUTTON_WIDTH - 2 * TITLE_PADDING;
    if appearance.title.is_empty() || available <= 0 {
        return Ok(());
    }
    let mut font = FontDescription::from_string(TITLE_FONT);
    font.set_weight(Weight::Medium);
    font.set_absolute_size((TITLE_SIZE * pango::SCALE) as f64);

    let layout = pangocairo::functions::create_layout(context);
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    layout.set_ellipsize(EllipsizeMode::End);
    layout.set_width(available * pango::SCALE);
    layout.set_text(&appearance.title);
    let (_, height) = layout.pixel_size();
    context.move_to(
        TITLE_PADDING as f64,
        (BORDER + (TITLEBAR_HEIGHT - height) / 2) as f64,
    );
    pangocairo::functions::show_layout(context, &layout);
    context.status()
}

fn paint(appearance: &Appearance) -> Result<cairo::ImageSurface, cairo::Error> {
    let width = appearance.width.max(1);
    let height = BORDER + TITLEBAR_HEIGHT;
    let scale = appearance.scale.max(1);
    let surface =
        cairo::ImageSurface::create(cairo::Format::ARgb32, width * scale, height * scale)?;
    let context = cairo::Context::new(&surface)?;
    context.scale(f64::from(scale), f64::from(scale));
    let (w, h) = (width as f64, height as f64);
    let radius = if appearance.rounded {
        CORNER_RADIUS
    } else {
        0.0
    };
    let (background, foreground) = if appearance.active {
        (SURFACE_CONTAINER_HIGH, ON_SURFACE)
    } else {
        (SURFACE_CONTAINER, ON_SURFACE_VARIANT)
    };

    set_color(&context, background, 1.0);
    outline(&context, w, h, radius, 0.0);
    context.close_path();
    context.fill()?;

    set_color(&context, foreground, 1.0);
    title(&context, appearance)?;

    for (index, button) in Button::FROM_RIGHT.into_iter().enumerate() {
        let left = width - BORDER - (index as i32 + 1) * BUTTON_WIDTH;
        context.save()?;
        context.translate(
            (left + BUTTON_WIDTH / 2) as f64,
            (BORDER + TITLEBAR_HEIGHT / 2) as f64,
        );
        let layer = if appearance.pressed == Some(button) {
            Some(PRESSED_LAYER)
        } else if appearance.hovered == Some(button) {
            Some(HOVER_LAYER)
        } else {
            None
        };
        if let Some(alpha) = layer {
            set_color(&context, foreground, alpha);
            context.new_path();
            context.arc(0.0, 0.0, STATE_LAYER_RADIUS, 0.0, TAU);
            context.fill()?;
        }
        set_color(&context, foreground, 1.0);
        context.new_path();
        icon(&context, button, appearance.maximized);
        context.stroke()?;
        context.restore()?;
    }

    let line = BORDER as f64;
    set_color(&context, OUTLINE_VARIANT, 1.0);
    context.set_line_width(line);
    context.set_line_cap(cairo::LineCap::Butt);
    context.set_line_join(cairo::LineJoin::Miter);
    outline(&context, w, h, radius, line / 2.0);
    context.stroke()?;

    drop(context);
    surface.flush();
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(appearance: &Appearance, x: i32, y: i32) -> [u8; 4] {
        let mut surface = paint(appearance).unwrap();
        let stride = surface.stride();
        let offset = (y * stride + x * 4) as usize;
        surface.data().unwrap()[offset..offset + 4]
            .try_into()
            .unwrap()
    }

    fn appearance(rounded: bool) -> Appearance {
        Appearance {
            width: 300,
            active: true,
            rounded,
            ..Appearance::default()
        }
    }

    #[test]
    fn floating_windows_have_rounded_corners() {
        assert_eq!(pixel(&appearance(true), 0, 0), [0; 4]);
        assert_eq!(pixel(&appearance(true), 299, 0), [0; 4]);
        assert_eq!(pixel(&appearance(true), 150, 20)[3], 0xff);
    }

    #[test]
    fn maximized_windows_have_square_corners() {
        let [r, g, b] = OUTLINE_VARIANT;
        assert_eq!(pixel(&appearance(false), 0, 0), [b, g, r, 0xff]);
    }
}
