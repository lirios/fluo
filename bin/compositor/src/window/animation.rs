// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The movement of a window to its task bar icon when minimized, and back.

use std::time::{Duration, Instant};

use smithay::utils::{Logical, Point, Rectangle};

pub(crate) const DURATION: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Animation {
    start: Instant,
    minimizing: bool,
    /// Where the window goes to or comes from, in the global space.
    pub(crate) icon: Rectangle<i32, Logical>,
}

/// How to draw a window at one point of its animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    /// Top left corner of the window.
    pub(crate) location: Point<f64, Logical>,
    pub(crate) scale: f64,
    pub(crate) alpha: f32,
}

impl Animation {
    /// Start moving towards or away from `icon`. An animation going the other way
    /// is reversed from where it is.
    pub(crate) fn new(
        minimizing: bool,
        icon: Rectangle<i32, Logical>,
        previous: Option<Animation>,
        now: Instant,
    ) -> Self {
        let done = previous
            .filter(|previous| previous.minimizing != minimizing)
            .map(|previous| DURATION.saturating_sub(now.duration_since(previous.start)))
            .unwrap_or_default();
        Self {
            start: now.checked_sub(done).unwrap_or(now),
            minimizing,
            icon,
        }
    }

    pub(crate) fn is_finished(&self, now: Instant) -> bool {
        now.duration_since(self.start) >= DURATION
    }

    /// The frame to draw for a window occupying `window` when not animated.
    pub(crate) fn frame(&self, window: Rectangle<i32, Logical>, now: Instant) -> Frame {
        let elapsed = now.duration_since(self.start).as_secs_f64();
        let time = (elapsed / DURATION.as_secs_f64()).min(1.0);
        // Ease in and out, which looks the same played backwards
        let eased = time * time * (3.0 - 2.0 * time);
        // How far the window is on its way into the icon
        let hidden = if self.minimizing { eased } else { 1.0 - eased };

        let window = window.to_f64();
        let icon = self.icon.to_f64();
        // Fit the icon without distorting the window
        let fit = (icon.size.w / window.size.w.max(1.0))
            .min(icon.size.h / window.size.h.max(1.0))
            .min(1.0);
        let scale = 1.0 + (fit - 1.0) * hidden;
        let from = (
            window.loc.x + window.size.w / 2.0,
            window.loc.y + window.size.h / 2.0,
        );
        let to = (
            icon.loc.x + icon.size.w / 2.0,
            icon.loc.y + icon.size.h / 2.0,
        );
        let center = (
            from.0 + (to.0 - from.0) * hidden,
            from.1 + (to.1 - from.1) * hidden,
        );
        Frame {
            location: (
                center.0 - window.size.w * scale / 2.0,
                center.1 - window.size.h * scale / 2.0,
            )
                .into(),
            scale,
            alpha: (1.0 - hidden) as f32,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window() -> Rectangle<i32, Logical> {
        Rectangle::new((100, 100).into(), (400, 200).into())
    }

    fn icon() -> Rectangle<i32, Logical> {
        Rectangle::new((600, 680).into(), (40, 40).into())
    }

    #[test]
    fn minimizing_goes_from_the_window_into_the_icon() {
        let now = Instant::now();
        let animation = Animation::new(true, icon(), None, now);
        let first = animation.frame(window(), now);
        assert_eq!(first.location, (100.0, 100.0).into());
        assert_eq!((first.scale, first.alpha), (1.0, 1.0));

        let last = animation.frame(window(), now + DURATION);
        assert_eq!(last.location, (600.0, 690.0).into());
        assert!((last.scale - 0.1).abs() < 1e-6);
        assert_eq!(last.alpha, 0.0);
        assert!(animation.is_finished(now + DURATION));
    }

    #[test]
    fn reversing_continues_from_the_same_place() {
        let now = Instant::now();
        let minimize = Animation::new(true, icon(), None, now);
        let later = now + DURATION / 5;
        let restore = Animation::new(false, icon(), Some(minimize), later);
        let (before, after) = (
            minimize.frame(window(), later),
            restore.frame(window(), later),
        );
        assert!((before.scale - after.scale).abs() < 1e-6);
        assert!((before.alpha - after.alpha).abs() < 1e-6);
    }
}
