// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Geometry of server-side decorations, independent of any Wayland object.

use smithay::utils::{Logical, Point, Rectangle, Size};

pub(crate) const BORDER: i32 = 1;
pub(crate) const TITLEBAR_HEIGHT: i32 = 40;
pub(crate) const BUTTON_WIDTH: i32 = 40;
/// Invisible area around a decorated window that starts a resize.
pub(crate) const RESIZE_MARGIN: i32 = 6;
const CORNER: i32 = 16;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Edges {
    pub(crate) top: bool,
    pub(crate) bottom: bool,
    pub(crate) left: bool,
    pub(crate) right: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Minimize,
    Maximize,
    Close,
}

impl Button {
    /// Buttons from right to left, as laid out in the titlebar.
    pub(crate) const FROM_RIGHT: [Button; 3] = [Button::Close, Button::Maximize, Button::Minimize];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Titlebar,
    Button(Button),
    Resize(Edges),
}

/// Space taken by the decorations on each side of the client's window geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Insets {
    pub(crate) top: i32,
    pub(crate) side: i32,
    pub(crate) bottom: i32,
}

impl Insets {
    pub(crate) fn new(server_side: bool) -> Self {
        if server_side {
            Self {
                top: BORDER + TITLEBAR_HEIGHT,
                side: BORDER,
                bottom: BORDER,
            }
        } else {
            Self::default()
        }
    }

    /// The outer rectangle of a window with the given client window geometry.
    pub(crate) fn outer(self, content: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new(
            content.loc - Point::from((self.side, self.top)),
            (
                content.size.w + 2 * self.side,
                content.size.h + self.top + self.bottom,
            )
                .into(),
        )
    }

    /// The client size that makes the whole window fill `outer`.
    pub(crate) fn content_size(self, outer: Size<i32, Logical>) -> Size<i32, Logical> {
        (
            (outer.w - 2 * self.side).max(1),
            (outer.h - self.top - self.bottom).max(1),
        )
            .into()
    }
}

/// Which decoration part is at `point`, relative to the top-left corner of a frame of
/// `size`. Returns `None` over the client area and outside the resize margin.
pub(crate) fn part_at(
    size: Size<i32, Logical>,
    point: Point<f64, Logical>,
    resizable: bool,
) -> Option<Part> {
    let (x, y) = (point.x.floor() as i32, point.y.floor() as i32);
    let margin = if resizable { RESIZE_MARGIN } else { 0 };
    if x < -margin || y < -margin || x >= size.w + margin || y >= size.h + margin {
        return None;
    }

    if resizable {
        let on_side = x < BORDER || x >= size.w - BORDER || y < BORDER || y >= size.h - BORDER;
        if on_side {
            // Corners are longer than the border is thick so they are easy to hit
            let horizontal = x < BORDER || x >= size.w - BORDER;
            let vertical = y < BORDER || y >= size.h - BORDER;
            return Some(Part::Resize(Edges {
                left: x < BORDER || (vertical && x < CORNER),
                right: x >= size.w - BORDER || (vertical && x >= size.w - CORNER),
                top: y < BORDER || (horizontal && y < CORNER),
                bottom: y >= size.h - BORDER || (horizontal && y >= size.h - CORNER),
            }));
        }
    }

    if !(0..BORDER + TITLEBAR_HEIGHT).contains(&y) || !(0..size.w).contains(&x) {
        return None;
    }
    let from_right = size.w - BORDER - 1 - x;
    if from_right >= 0 {
        if let Some(button) = Button::FROM_RIGHT.get((from_right / BUTTON_WIDTH) as usize) {
            return Some(Part::Button(*button));
        }
    }
    Some(Part::Titlebar)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i32, i32) = (402, 334);

    fn at(x: i32, y: i32) -> Option<Part> {
        part_at(SIZE.into(), (x as f64, y as f64).into(), true)
    }

    #[test]
    fn server_side_insets_surround_the_content() {
        let content = Rectangle::new((10, 20).into(), (400, 300).into());
        let outer = Insets::new(true).outer(content);
        let size = (402, 342).into();
        assert_eq!(outer, Rectangle::new((9, -21).into(), size));
        assert_eq!(Insets::new(true).content_size(outer.size), content.size);
    }

    #[test]
    fn client_side_insets_add_nothing() {
        let content = Rectangle::new((10, 20).into(), (400, 300).into());
        assert_eq!(Insets::new(false).outer(content), content);
    }

    #[test]
    fn finds_titlebar_and_buttons() {
        assert_eq!(at(100, 16), Some(Part::Titlebar));
        assert_eq!(at(400, 16), Some(Part::Button(Button::Close)));
        assert_eq!(
            at(401 - BUTTON_WIDTH - 1, 16),
            Some(Part::Button(Button::Maximize))
        );
        assert_eq!(
            at(401 - 2 * BUTTON_WIDTH - 1, 16),
            Some(Part::Button(Button::Minimize))
        );
        assert_eq!(at(401 - 3 * BUTTON_WIDTH - 1, 16), Some(Part::Titlebar));
    }

    #[test]
    fn client_area_is_not_decoration() {
        assert_eq!(at(200, 100), None);
        assert_eq!(at(1, BORDER + TITLEBAR_HEIGHT), None);
    }

    #[test]
    fn margin_and_border_resize() {
        let left = Edges {
            left: true,
            ..Edges::default()
        };
        assert_eq!(at(-3, 100), Some(Part::Resize(left)));
        assert_eq!(at(0, 100), Some(Part::Resize(left)));
        assert_eq!(
            at(-2, -2),
            Some(Part::Resize(Edges {
                left: true,
                top: true,
                ..Edges::default()
            }))
        );
        assert_eq!(at(-RESIZE_MARGIN - 1, 100), None);
    }

    #[test]
    fn fixed_size_windows_have_no_resize_area() {
        let size = SIZE.into();
        assert_eq!(part_at(size, (-3.0, 100.0).into(), false), None);
        assert_eq!(
            part_at(size, (100.0, 0.0).into(), false),
            Some(Part::Titlebar)
        );
    }
}
