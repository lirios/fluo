// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pointer events, including clicks on server-side decorations.

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend,
        PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::pointer::{
        AxisFrame, ButtonEvent, CursorIcon, Focus, GrabStartData, MotionEvent, RelativeMotionEvent,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Serial},
};

use super::{
    Target,
    grabs::{MoveGrab, ResizeGrab, resize_cursor},
};
use crate::{
    state::Aurora,
    window::{
        Window,
        frame::{Button, Edges, Part},
    },
};

// Linux input event codes
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const DOUBLE_CLICK_MS: u32 = 400;

/// Keep a location on the pixels of an area.
fn clamp_to(location: Point<f64, Logical>, area: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    let min = area.loc.to_f64();
    let max = (area.loc + area.size).to_f64() - Point::from((1.0, 1.0));
    (
        location.x.clamp(min.x, max.x.max(min.x)),
        location.y.clamp(min.y, max.y.max(min.y)),
    )
        .into()
}

#[derive(Default)]
pub(crate) struct PointerState {
    /// Cursor chosen by the compositor, which wins over the client's.
    pub(crate) cursor: Option<CursorIcon>,
    /// The focus last given to the pointer, to notice windows moving under it.
    focus: Option<(WlSurface, Point<f64, Logical>)>,
    /// A decoration button that is being clicked.
    pressed: Option<(Window, Button)>,
    last_titlebar_click: Option<(Window, u32)>,
}

impl PointerState {
    /// Forget about a click in progress and the compositor's cursor.
    pub(crate) fn reset(&mut self) {
        if let Some((window, _)) = self.pressed.take() {
            window.update_state(|state| state.pressed = None);
        }
        self.cursor = None;
        self.last_titlebar_click = None;
    }
}

impl Aurora {
    /// Update the cursor shape and button highlight for what is under the pointer.
    fn update_decoration_hover(&mut self, target: Option<&Target>) {
        let part = match target {
            Some(Target::Decoration(window, part)) => Some((window, *part)),
            _ => None,
        };
        for window in &self.windows {
            let hovered = match part {
                Some((over, Part::Button(button))) if over == window => Some(button),
                _ => None,
            };
            window.update_state(|state| state.hovered = hovered);
        }
        if !self.seat.get_pointer().unwrap().is_grabbed() {
            self.pointer.cursor = match part {
                Some((_, Part::Resize(edges))) => Some(resize_cursor(edges)),
                Some(_) => Some(CursorIcon::Default),
                None => None,
            };
        }
    }

    pub(crate) fn move_pointer(&mut self, location: Point<f64, Logical>, time: u32) {
        self.pointer_moved(location, time);
        self.seat.get_pointer().unwrap().frame(self);
    }

    /// Move the pointer without ending the frame, and return its new focus.
    fn pointer_moved(
        &mut self,
        location: Point<f64, Logical>,
        time: u32,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let pointer = self.seat.get_pointer().unwrap();
        let target = self.target_at(location);
        self.update_decoration_hover(target.as_ref());
        let focus = target.and_then(|target| target.surface());
        self.pointer.focus = focus.clone();
        pointer.motion(
            self,
            focus.clone(),
            &MotionEvent {
                location,
                serial: SERIAL_COUNTER.next_serial(),
                time,
            },
        );
        focus
    }

    /// Update the pointer focus after windows moved, appeared or disappeared.
    pub(crate) fn refresh_pointer_focus(&mut self, time: u32) {
        let pointer = self.seat.get_pointer().unwrap();
        if pointer.is_grabbed() {
            return;
        }
        let location = pointer.current_location();
        let focus = self.target_at(location).and_then(|target| target.surface());
        if focus != self.pointer.focus {
            self.move_pointer(location, time);
        }
    }

    pub(super) fn pointer_motion<B: InputBackend>(&mut self, event: B::PointerMotionAbsoluteEvent) {
        let Some(geometry) = self.output_geometry() else {
            return;
        };
        let location = event.position_transformed(geometry.size) + geometry.loc.to_f64();
        self.move_pointer(location, event.time_msec());
    }

    /// Motion of a mouse or touchpad, which stops at the edges of the output.
    pub(super) fn pointer_motion_relative<B: InputBackend>(
        &mut self,
        event: B::PointerMotionEvent,
    ) {
        let Some(geometry) = self.output_geometry() else {
            return;
        };
        let pointer = self.seat.get_pointer().unwrap();
        let location = clamp_to(pointer.current_location() + event.delta(), geometry);
        let focus = self.pointer_moved(location, event.time_msec());
        // For clients that lock or confine the pointer, such as games
        pointer.relative_motion(
            self,
            focus,
            &RelativeMotionEvent {
                delta: event.delta(),
                delta_unaccel: event.delta_unaccel(),
                utime: event.time(),
            },
        );
        pointer.frame(self);
    }

    /// Focus whatever was clicked or touched.
    pub(super) fn focus_target(&mut self, target: Option<&Target>) {
        match target {
            Some(Target::Window(window, ..) | Target::Decoration(window, _)) => {
                self.activate_window(window);
            }
            Some(Target::Layer(layer, ..)) => {
                if layer.can_receive_keyboard_focus() {
                    self.set_keyboard_focus(Some(layer.wl_surface().clone()));
                }
            }
            // The lock surface already has the keyboard
            Some(Target::Lock(..)) => {}
            None => self.set_keyboard_focus(None),
        }
    }

    pub(super) fn pointer_button<B: InputBackend>(&mut self, event: B::PointerButtonEvent) {
        let pointer = self.seat.get_pointer().unwrap();
        let serial = SERIAL_COUNTER.next_serial();
        let button = event.button_code();
        let state = event.state();
        let time = event.time_msec();
        let location = pointer.current_location();
        let send = |aurora: &mut Self| {
            let pointer = aurora.seat.get_pointer().unwrap();
            pointer.button(
                aurora,
                &ButtonEvent {
                    button,
                    state,
                    serial,
                    time,
                },
            );
            pointer.frame(aurora);
        };

        if state == ButtonState::Released {
            send(self);
            if button == BTN_LEFT {
                self.release_decoration_button(location);
            }
            return;
        }
        if pointer.is_grabbed() {
            send(self);
            return;
        }

        let target = self.target_at(location);
        self.focus_target(target.as_ref());

        // Super and drag moves or resizes a window from anywhere inside it
        let logo =
            self.seat.get_keyboard().unwrap().modifier_state().logo && !self.shortcuts_inhibited();
        let window = match &target {
            Some(Target::Window(window, ..) | Target::Decoration(window, _)) => Some(window),
            _ => None,
        };
        if let Some(window) = window.filter(|_| logo && matches!(button, BTN_LEFT | BTN_RIGHT)) {
            let start = GrabStartData {
                focus: None,
                button,
                location,
            };
            if button == BTN_LEFT {
                self.start_move(window, start, serial);
            } else {
                let edges = self.nearest_corner(window, location);
                self.start_resize(window, edges, start, serial);
            }
            // The grab is set first so that the client never sees the press
            send(self);
            return;
        }

        send(self);
        if let Some(Target::Decoration(window, part)) = target
            && button == BTN_LEFT
        {
            self.press_decoration(&window, part, location, serial, time);
        }
    }

    fn press_decoration(
        &mut self,
        window: &Window,
        part: Part,
        location: Point<f64, Logical>,
        serial: Serial,
        time: u32,
    ) {
        let start = GrabStartData {
            focus: None,
            button: BTN_LEFT,
            location,
        };
        match part {
            Part::Button(button) => {
                window.update_state(|state| state.pressed = Some(button));
                self.pointer.pressed = Some((window.clone(), button));
            }
            Part::Resize(edges) => self.start_resize(window, edges, start, serial),
            Part::Titlebar => {
                let double = self
                    .pointer
                    .last_titlebar_click
                    .take()
                    .is_some_and(|(last, at)| {
                        &last == window && time.wrapping_sub(at) <= DOUBLE_CLICK_MS
                    });
                if double {
                    self.toggle_maximized(window);
                } else {
                    self.pointer.last_titlebar_click = Some((window.clone(), time));
                    self.start_move(window, start, serial);
                }
            }
        }
    }

    /// Buttons act on release, so moving away before releasing cancels the click.
    fn release_decoration_button(&mut self, location: Point<f64, Logical>) {
        let Some((window, button)) = self.pointer.pressed.take() else {
            return;
        };
        window.update_state(|state| state.pressed = None);
        let still_over = matches!(
            self.target_at(location),
            Some(Target::Decoration(over, Part::Button(other))) if over == window && other == button
        );
        if !still_over {
            return;
        }
        match button {
            Button::Close => self.close_window(&window),
            Button::Maximize => self.toggle_maximized(&window),
            Button::Minimize => self.minimize_window(&window),
        }
    }

    fn nearest_corner(&self, window: &Window, location: Point<f64, Logical>) -> Edges {
        let Some(geometry) = self.space.element_geometry(window) else {
            return Edges::default();
        };
        let left = location.x < (geometry.loc.x + geometry.size.w / 2) as f64;
        let top = location.y < (geometry.loc.y + geometry.size.h / 2) as f64;
        Edges {
            left,
            right: !left,
            top,
            bottom: !top,
        }
    }

    pub(crate) fn start_move(
        &mut self,
        window: &Window,
        start: GrabStartData<Self>,
        serial: Serial,
    ) {
        if let Some(grab) = MoveGrab::new(self, window, start) {
            let pointer = self.seat.get_pointer().unwrap();
            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    pub(crate) fn start_resize(
        &mut self,
        window: &Window,
        edges: Edges,
        start: GrabStartData<Self>,
        serial: Serial,
    ) {
        if let Some(grab) = ResizeGrab::new(self, window, edges, start) {
            let pointer = self.seat.get_pointer().unwrap();
            pointer.set_grab(self, grab, serial, Focus::Clear);
        }
    }

    pub(super) fn pointer_axis<B: InputBackend>(&mut self, event: B::PointerAxisEvent) {
        let pointer = self.seat.get_pointer().unwrap();
        let source = event.source();
        let mut frame = AxisFrame::new(event.time_msec()).source(source);
        for axis in [Axis::Horizontal, Axis::Vertical] {
            let discrete = event.amount_v120(axis);
            let amount = event
                .amount(axis)
                .unwrap_or_else(|| discrete.unwrap_or(0.0) / 8.0);
            if amount != 0.0 {
                // Natural scrolling inverts it, which apps may want to
                // undo, such as for a slider
                frame = frame
                    .value(axis, amount)
                    .relative_direction(axis, event.relative_direction(axis));
                if let Some(discrete) = discrete {
                    frame = frame.v120(axis, discrete as i32);
                }
            } else if source == AxisSource::Finger && event.amount(axis).is_some() {
                frame = frame.stop(axis);
            }
        }
        pointer.axis(self, frame);
        pointer.frame(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_stay_on_the_pixels_of_the_area() {
        let area = Rectangle::new((100, 50).into(), (1280, 720).into());
        let clamp = |x, y| {
            let point = clamp_to((x, y).into(), area);
            (point.x, point.y)
        };
        assert_eq!(clamp(500.5, 300.25), (500.5, 300.25));
        assert_eq!(clamp(-20.0, 2000.0), (100.0, 769.0));
        assert_eq!(clamp(1500.0, 10.0), (1379.0, 50.0));
    }
}
