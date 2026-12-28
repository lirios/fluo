// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Pointer grabs for interactive move and resize.

use smithay::{
    input::pointer::{
        AxisFrame, ButtonEvent, CursorIcon, GestureHoldBeginEvent, GestureHoldEndEvent,
        GesturePinchBeginEvent, GesturePinchEndEvent, GesturePinchUpdateEvent,
        GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent, GrabStartData,
        MotionEvent, PointerGrab, PointerInnerHandle, RelativeMotionEvent,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Size},
};

use crate::{
    state::Aurora,
    window::{Layout, ResizeAnchor, Window, WindowId, frame::Edges},
};

/// How far a maximized or tiled window is dragged before it floats.
const RESTORE_DISTANCE: f64 = 8.0;

type Focused = Option<(WlSurface, Point<f64, Logical>)>;

pub(crate) fn resize_cursor(edges: Edges) -> CursorIcon {
    match (edges.top, edges.bottom, edges.left, edges.right) {
        (true, _, true, _) => CursorIcon::NwResize,
        (true, _, _, true) => CursorIcon::NeResize,
        (_, true, true, _) => CursorIcon::SwResize,
        (_, true, _, true) => CursorIcon::SeResize,
        (true, ..) => CursorIcon::NResize,
        (_, true, ..) => CursorIcon::SResize,
        (_, _, true, _) => CursorIcon::WResize,
        _ => CursorIcon::EResize,
    }
}

/// Swallows every pointer event. Set while taking the pointer away from a client,
/// so that it gets nothing but the leave event.
pub(crate) struct DetachGrab(pub(crate) GrabStartData<Aurora>);

impl PointerGrab<Aurora> for DetachGrab {
    fn motion(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: Focused,
        _: &MotionEvent,
    ) {
    }

    fn relative_motion(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: Focused,
        _: &RelativeMotionEvent,
    ) {
    }

    fn button(&mut self, _: &mut Aurora, _: &mut PointerInnerHandle<'_, Aurora>, _: &ButtonEvent) {}

    fn axis(&mut self, _: &mut Aurora, _: &mut PointerInnerHandle<'_, Aurora>, _: AxisFrame) {}

    // Ends the group of events holding the leave
    fn frame(&mut self, data: &mut Aurora, handle: &mut PointerInnerHandle<'_, Aurora>) {
        handle.frame(data);
    }

    fn gesture_swipe_begin(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GestureSwipeBeginEvent,
    ) {
    }

    fn gesture_swipe_update(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GestureSwipeUpdateEvent,
    ) {
    }

    fn gesture_swipe_end(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GestureSwipeEndEvent,
    ) {
    }

    fn gesture_pinch_begin(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GesturePinchBeginEvent,
    ) {
    }

    fn gesture_pinch_update(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GesturePinchUpdateEvent,
    ) {
    }

    fn gesture_pinch_end(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GesturePinchEndEvent,
    ) {
    }

    fn gesture_hold_begin(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GestureHoldBeginEvent,
    ) {
    }

    fn gesture_hold_end(
        &mut self,
        _: &mut Aurora,
        _: &mut PointerInnerHandle<'_, Aurora>,
        _: &GestureHoldEndEvent,
    ) {
    }

    fn start_data(&self) -> &GrabStartData<Aurora> {
        &self.0
    }

    fn unset(&mut self, _: &mut Aurora) {}
}

/// Client size after dragging `edges` by `delta`, within the client's size limits.
fn resized(
    initial: Size<i32, Logical>,
    edges: Edges,
    delta: Point<f64, Logical>,
    (min, max): (Size<i32, Logical>, Size<i32, Logical>),
) -> Size<i32, Logical> {
    let axis = |initial: i32, grows: bool, shrinks: bool, delta: f64, min: i32, max: i32| {
        let size = if grows {
            initial + delta.round() as i32
        } else if shrinks {
            initial - delta.round() as i32
        } else {
            initial
        };
        let size = if max > 0 { size.min(max) } else { size };
        size.max(min).max(1)
    };
    (
        axis(initial.w, edges.right, edges.left, delta.x, min.w, max.w),
        axis(initial.h, edges.bottom, edges.top, delta.y, min.h, max.h),
    )
        .into()
}

// Grabs must be Send, while windows are not, so a grab names its window by id
pub(crate) struct MoveGrab {
    start: GrabStartData<Aurora>,
    window: WindowId,
    origin: Point<i32, Logical>,
}

impl MoveGrab {
    pub(crate) fn new(
        aurora: &mut Aurora,
        window: &Window,
        start: GrabStartData<Aurora>,
    ) -> Option<Self> {
        if window.is_fullscreen() {
            return None;
        }
        let origin = aurora.space.element_location(window)?;
        aurora.pointer.cursor = Some(CursorIcon::Grabbing);
        Some(Self {
            start,
            window: window.id(),
            origin,
        })
    }

    fn drag(&mut self, aurora: &mut Aurora, location: Point<f64, Logical>) {
        let Some(window) = aurora.window_by_id(self.window) else {
            return;
        };
        let delta = location - self.start.location;
        if window.state().layout != Layout::Floating {
            if delta.x.hypot(delta.y) < RESTORE_DISTANCE {
                return;
            }
            self.float(aurora, &window, location);
            return;
        }
        let mut moved = self.origin + delta.to_i32_round();
        // The titlebar must not disappear above the work area
        if let Some(area) = aurora
            .output_at(location)
            .and_then(|output| aurora.work_area(&output))
            && window.is_decorated()
        {
            moved.y = moved.y.max(area.loc.y);
        }
        aurora.move_window(&window, moved);
    }

    /// Restore a maximized or tiled window, keeping it under the pointer.
    fn float(&mut self, aurora: &mut Aurora, window: &Window, location: Point<f64, Logical>) {
        let Some(geometry) = aurora.space.element_geometry(window) else {
            return;
        };
        let insets = window.pending_insets();
        let restored = window
            .state()
            .restore
            .map(|restore| restore.size.w)
            .filter(|width| *width > 0)
            .unwrap_or(geometry.size.w / 2)
            + 2 * insets.side;
        let across =
            (self.start.location.x - geometry.loc.x as f64) / geometry.size.w.max(1) as f64;
        let down = self.start.location.y - geometry.loc.y as f64;
        let origin: Point<i32, Logical> = (
            (location.x - across * restored as f64).round() as i32,
            (location.y - down).round() as i32,
        )
            .into();
        window.update_state(|state| {
            if let Some(restore) = state.restore.as_mut() {
                restore.location = origin;
            }
        });
        aurora.set_layout(window, Layout::Floating);
        aurora.move_window(window, origin);
        self.origin = origin;
        self.start.location = location;
    }
}

pub(crate) struct ResizeGrab {
    start: GrabStartData<Aurora>,
    window: WindowId,
    edges: Edges,
    initial: Size<i32, Logical>,
}

impl ResizeGrab {
    pub(crate) fn new(
        aurora: &mut Aurora,
        window: &Window,
        edges: Edges,
        start: GrabStartData<Aurora>,
    ) -> Option<Self> {
        if window.is_fullscreen() || !window.is_resizable() {
            return None;
        }
        let geometry = aurora.space.element_geometry(window)?;
        let initial = window.content().size;
        // A tiled window floats from where it is once it is resized
        window.update_state(|state| {
            state.layout = Layout::Floating;
            state.resize = Some(ResizeAnchor {
                edges,
                right: geometry.loc.x + geometry.size.w,
                bottom: geometry.loc.y + geometry.size.h,
                finished: false,
            });
        });
        window.set_layout_state(Layout::Floating);
        aurora.pointer.cursor = Some(resize_cursor(edges));
        Some(Self {
            start,
            window: window.id(),
            edges,
            initial,
        })
    }

    fn drag(&mut self, aurora: &mut Aurora, location: Point<f64, Logical>) {
        let Some(window) = aurora.window_by_id(self.window) else {
            return;
        };
        let size = resized(
            self.initial,
            self.edges,
            location - self.start.location,
            window.size_limits(),
        );
        window.set_resizing_state(true);
        window.set_size(Some(size));
        window.configure();
    }

    fn finish(&mut self, aurora: &mut Aurora) {
        let Some(window) = aurora.window_by_id(self.window) else {
            return;
        };
        window.update_state(|state| {
            if let Some(anchor) = state.resize.as_mut() {
                anchor.finished = true;
            }
        });
        window.set_resizing_state(false);
        window.configure();
    }
}

macro_rules! impl_drag_grab {
    ($grab:ty, $finish:expr) => {
        impl PointerGrab<Aurora> for $grab {
            fn motion(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                _focus: Focused,
                event: &MotionEvent,
            ) {
                // Clients get no pointer events during the grab
                handle.motion(data, None, event);
                self.drag(data, event.location);
            }

            fn relative_motion(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                _focus: Focused,
                event: &RelativeMotionEvent,
            ) {
                handle.relative_motion(data, None, event);
            }

            fn button(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &ButtonEvent,
            ) {
                handle.button(data, event);
                if !handle.current_pressed().contains(&self.start.button) {
                    handle.unset_grab(self, data, event.serial, event.time, true);
                }
            }

            fn axis(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                details: AxisFrame,
            ) {
                handle.axis(data, details);
            }

            fn frame(&mut self, data: &mut Aurora, handle: &mut PointerInnerHandle<'_, Aurora>) {
                handle.frame(data);
            }

            fn gesture_swipe_begin(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GestureSwipeBeginEvent,
            ) {
                handle.gesture_swipe_begin(data, event);
            }

            fn gesture_swipe_update(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GestureSwipeUpdateEvent,
            ) {
                handle.gesture_swipe_update(data, event);
            }

            fn gesture_swipe_end(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GestureSwipeEndEvent,
            ) {
                handle.gesture_swipe_end(data, event);
            }

            fn gesture_pinch_begin(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GesturePinchBeginEvent,
            ) {
                handle.gesture_pinch_begin(data, event);
            }

            fn gesture_pinch_update(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GesturePinchUpdateEvent,
            ) {
                handle.gesture_pinch_update(data, event);
            }

            fn gesture_pinch_end(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GesturePinchEndEvent,
            ) {
                handle.gesture_pinch_end(data, event);
            }

            fn gesture_hold_begin(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GestureHoldBeginEvent,
            ) {
                handle.gesture_hold_begin(data, event);
            }

            fn gesture_hold_end(
                &mut self,
                data: &mut Aurora,
                handle: &mut PointerInnerHandle<'_, Aurora>,
                event: &GestureHoldEndEvent,
            ) {
                handle.gesture_hold_end(data, event);
            }

            fn start_data(&self) -> &GrabStartData<Aurora> {
                &self.start
            }

            fn unset(&mut self, data: &mut Aurora) {
                data.pointer.cursor = None;
                #[allow(clippy::redundant_closure_call)]
                ($finish)(self, data);
            }
        }
    };
}

impl_drag_grab!(MoveGrab, |_: &mut MoveGrab, _: &mut Aurora| {});
impl_drag_grab!(ResizeGrab, ResizeGrab::finish);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_outwards_grows_from_any_edge() {
        let top_left = Edges {
            top: true,
            left: true,
            ..Edges::default()
        };
        let none = (Size::default(), Size::default());
        let size = resized((400, 300).into(), top_left, (-10.0, -20.0).into(), none);
        assert_eq!(size, (410, 320).into());
    }

    #[test]
    fn size_limits_are_respected() {
        let corner = Edges {
            bottom: true,
            right: true,
            ..Edges::default()
        };
        let limits = ((200, 200).into(), (500, 0).into());
        let initial = (400, 300).into();
        let grown = resized(initial, corner, (900.0, 900.0).into(), limits);
        assert_eq!(grown, (500, 1200).into());
        let shrunk = resized(initial, corner, (-900.0, -900.0).into(), limits);
        assert_eq!(shrunk, (200, 200).into());
    }
}
