// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! An input backend that produces whatever events a test asks for.

use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisRelativeDirection, AxisSource, ButtonState, Device,
    DeviceCapability, Event, InputBackend, KeyState, KeyboardKeyEvent, Keycode, PointerAxisEvent,
    PointerButtonEvent, PointerMotionAbsoluteEvent, PointerMotionEvent, Switch, SwitchState,
    SwitchToggleEvent, TouchDownEvent, TouchEvent, TouchFrameEvent, TouchMotionEvent, TouchSlot,
    TouchUpEvent, UnusedEvent,
};

pub(super) struct Backend;

#[derive(PartialEq, Eq, Hash)]
pub(super) struct TestDevice;

impl Device for TestDevice {
    fn id(&self) -> String {
        "test".into()
    }

    fn name(&self) -> String {
        "test".into()
    }

    fn has_capability(&self, _capability: DeviceCapability) -> bool {
        true
    }

    fn usb_id(&self) -> Option<(u32, u32)> {
        None
    }

    fn syspath(&self) -> Option<std::path::PathBuf> {
        None
    }
}

macro_rules! event {
    ($name:ident) => {
        impl Event<Backend> for $name {
            fn time(&self) -> u64 {
                self.time as u64 * 1000
            }

            fn device(&self) -> TestDevice {
                TestDevice
            }
        }
    };
}

pub(super) struct SwitchToggle {
    pub(super) switch: Switch,
    pub(super) state: SwitchState,
    pub(super) time: u32,
}
event!(SwitchToggle);

impl SwitchToggleEvent<Backend> for SwitchToggle {
    fn switch(&self) -> Option<Switch> {
        Some(self.switch)
    }

    fn state(&self) -> SwitchState {
        self.state
    }
}

pub(super) struct Key {
    pub(super) code: u32,
    pub(super) state: KeyState,
    pub(super) time: u32,
}
event!(Key);

impl KeyboardKeyEvent<Backend> for Key {
    fn key_code(&self) -> Keycode {
        // XKB key codes are offset from Linux ones
        (self.code + 8).into()
    }

    fn state(&self) -> KeyState {
        self.state
    }

    fn count(&self) -> u32 {
        1
    }
}

pub(super) struct Button {
    pub(super) code: u32,
    pub(super) state: ButtonState,
    pub(super) time: u32,
}
event!(Button);

impl PointerButtonEvent<Backend> for Button {
    fn button_code(&self) -> u32 {
        self.code
    }

    fn state(&self) -> ButtonState {
        self.state
    }
}

/// Position in output coordinates.
pub(super) struct Motion {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) time: u32,
}
event!(Motion);

impl AbsolutePositionEvent<Backend> for Motion {
    fn x(&self) -> f64 {
        self.x
    }

    fn y(&self) -> f64 {
        self.y
    }

    fn x_transformed(&self, _width: i32) -> f64 {
        self.x
    }

    fn y_transformed(&self, _height: i32) -> f64 {
        self.y
    }
}

impl PointerMotionAbsoluteEvent<Backend> for Motion {}

/// Motion of a mouse, by a number of pixels.
pub(super) struct RelativeMotion {
    pub(super) dx: f64,
    pub(super) dy: f64,
    pub(super) time: u32,
}
event!(RelativeMotion);

impl PointerMotionEvent<Backend> for RelativeMotion {
    fn delta_x(&self) -> f64 {
        self.dx
    }

    fn delta_y(&self) -> f64 {
        self.dy
    }

    fn delta_x_unaccel(&self) -> f64 {
        self.dx
    }

    fn delta_y_unaccel(&self) -> f64 {
        self.dy
    }
}

/// A vertical scroll of one wheel step.
pub(super) struct Wheel {
    pub(super) direction: AxisRelativeDirection,
    pub(super) time: u32,
}
event!(Wheel);

impl PointerAxisEvent<Backend> for Wheel {
    fn amount(&self, axis: Axis) -> Option<f64> {
        (axis == Axis::Vertical).then_some(15.0)
    }

    fn amount_v120(&self, axis: Axis) -> Option<f64> {
        (axis == Axis::Vertical).then_some(120.0)
    }

    fn source(&self) -> AxisSource {
        AxisSource::Wheel
    }

    fn relative_direction(&self, _axis: Axis) -> AxisRelativeDirection {
        self.direction
    }
}

/// A finger in output coordinates.
pub(super) struct Touch {
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) time: u32,
}
event!(Touch);

impl AbsolutePositionEvent<Backend> for Touch {
    fn x(&self) -> f64 {
        self.x
    }

    fn y(&self) -> f64 {
        self.y
    }

    fn x_transformed(&self, _width: i32) -> f64 {
        self.x
    }

    fn y_transformed(&self, _height: i32) -> f64 {
        self.y
    }
}

impl TouchEvent<Backend> for Touch {
    fn slot(&self) -> TouchSlot {
        Some(0).into()
    }
}

impl TouchDownEvent<Backend> for Touch {}
impl TouchMotionEvent<Backend> for Touch {}
impl TouchUpEvent<Backend> for Touch {}
impl TouchFrameEvent<Backend> for Touch {}

impl InputBackend for Backend {
    type Device = TestDevice;
    type KeyboardKeyEvent = Key;
    type PointerAxisEvent = Wheel;
    type PointerButtonEvent = Button;
    type PointerMotionEvent = RelativeMotion;
    type PointerMotionAbsoluteEvent = Motion;
    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = Touch;
    type TouchUpEvent = Touch;
    type TouchMotionEvent = Touch;
    type TouchCancelEvent = UnusedEvent;
    type TouchFrameEvent = Touch;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;
    type SwitchToggleEvent = SwitchToggle;
    type SpecialEvent = ();
}
