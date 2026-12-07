// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Touch events. Tapping a decoration button works like clicking it.

use smithay::{
    backend::input::{AbsolutePositionEvent, Event, InputBackend, TouchEvent},
    input::touch::{DownEvent, MotionEvent, UpEvent},
    utils::{Logical, Point, SERIAL_COUNTER},
};

use super::Target;
use crate::{
    state::Aurora,
    window::frame::{Button, Part},
};

impl Aurora {
    fn touch_location<B: InputBackend>(
        &self,
        event: &impl AbsolutePositionEvent<B>,
    ) -> Option<Point<f64, Logical>> {
        let geometry = self.output_geometry()?;
        Some(event.position_transformed(geometry.size) + geometry.loc.to_f64())
    }

    pub(super) fn touch_down<B: InputBackend>(&mut self, event: B::TouchDownEvent) {
        let Some(location) = self.touch_location::<B>(&event) else {
            return;
        };
        let target = self.target_at(location);
        self.focus_target(target.as_ref());
        if let Some(Target::Decoration(window, Part::Button(button))) = &target {
            match button {
                Button::Close => self.close_window(window),
                Button::Maximize => self.toggle_maximized(window),
                Button::Minimize => self.minimize_window(window),
            }
        }
        let touch = self.seat.get_touch().unwrap();
        touch.down(
            self,
            target.and_then(|target| target.surface()),
            &DownEvent {
                slot: event.slot(),
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time: event.time_msec(),
            },
        );
    }

    pub(super) fn touch_motion<B: InputBackend>(&mut self, event: B::TouchMotionEvent) {
        let Some(location) = self.touch_location::<B>(&event) else {
            return;
        };
        let focus = self.target_at(location).and_then(|target| target.surface());
        let touch = self.seat.get_touch().unwrap();
        touch.motion(
            self,
            focus,
            &MotionEvent {
                slot: event.slot(),
                location,
                time: event.time_msec(),
            },
        );
    }

    pub(super) fn touch_up<B: InputBackend>(&mut self, event: B::TouchUpEvent) {
        let touch = self.seat.get_touch().unwrap();
        touch.up(
            self,
            &UpEvent {
                slot: event.slot(),
                serial: SERIAL_COUNTER.next_serial(),
                time: event.time_msec(),
            },
        );
    }
}
