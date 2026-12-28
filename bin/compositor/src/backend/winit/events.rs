// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The windows of the nested backend and what happens to them, as a source of
//! the event loop. smithay's own backend has one window only.

use std::{cell::RefCell, io, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

use smithay::{
    backend::input::{
        self, AbsolutePositionEvent, Axis, AxisRelativeDirection, AxisSource, ButtonState, Device,
        DeviceCapability, InputBackend, InputEvent, KeyState, KeyboardKeyEvent, Keycode,
        PointerAxisEvent, PointerButtonEvent, PointerMotionAbsoluteEvent, TouchCancelEvent,
        TouchDownEvent, TouchEvent, TouchMotionEvent, TouchSlot, TouchUpEvent, UnusedEvent,
    },
    reexports::{
        calloop::{
            self, EventSource, Interest, Mode, Poll, PostAction, Readiness, Token, TokenFactory,
            generic::Generic,
        },
        winit::{
            application::ApplicationHandler,
            dpi::PhysicalPosition,
            error::{EventLoopError, OsError},
            event::{ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent},
            event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle},
            platform::{
                pump_events::{EventLoopExtPumpEvents, PumpStatus},
                scancode::PhysicalKeyExtScancode,
            },
            raw_window_handle::{HasWindowHandle, RawWindowHandle},
            window::{Window, WindowAttributes, WindowId},
        },
    },
    utils::{Clock, Monotonic},
};

/// What happened to a window
pub(super) enum Event {
    /// A window that was asked for is there, or could not be made
    Created {
        name: String,
        window: Result<Arc<Window>, OsError>,
    },
    Changed(WindowId, Change),
}

pub(super) enum Change {
    Resized,
    /// It lost the keyboard
    Unfocused,
    Input(InputEvent<Host>),
    CloseRequested,
    Redraw,
}

/// Asks for windows, by the name of their screen. They can only be made while
/// the events are handled.
#[derive(Clone, Default)]
pub(super) struct Requests(Rc<RefCell<Vec<(String, WindowAttributes)>>>);

impl Requests {
    pub(super) fn window(&self, name: String, attributes: WindowAttributes) {
        self.0.borrow_mut().push((name, attributes));
    }

    /// Forgets a window that was asked for and is not there yet.
    pub(super) fn cancel(&self, name: &str) {
        self.0.borrow_mut().retain(|(other, _)| other != name);
    }
}

pub(super) struct Source {
    event_loop: Generic<EventLoop<()>>,
    app: App,
    token: Option<Token>,
}

struct App {
    requests: Requests,
    /// The windows, weak because the screens own them
    windows: Vec<std::sync::Weak<Window>>,
    events: Vec<Event>,
    clock: Clock<Monotonic>,
    keys: u32,
}

impl Source {
    pub(super) fn new(requests: Requests) -> Result<Self, EventLoopError> {
        let event_loop = EventLoop::builder().build()?;
        event_loop.set_control_flow(ControlFlow::Poll);
        Ok(Self {
            event_loop: Generic::new(event_loop, Interest::READ, Mode::Level),
            app: App {
                requests,
                windows: Vec::new(),
                events: Vec::new(),
                clock: Clock::new(),
                keys: 0,
            },
            token: None,
        })
    }

    pub(super) fn display(&mut self) -> OwnedDisplayHandle {
        // SAFETY: the event loop is not dropped
        unsafe { self.event_loop.get_mut() }.owned_display_handle()
    }

    /// Makes the windows asked for, and returns what happened so far.
    pub(super) fn dispatch(&mut self) -> (Vec<Event>, PumpStatus) {
        // SAFETY: the event loop is not dropped
        let event_loop = unsafe { self.event_loop.get_mut() };
        let status = event_loop.pump_app_events(Some(Duration::ZERO), &mut self.app);
        (std::mem::take(&mut self.app.events), status)
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let requests = std::mem::take(&mut *self.requests.0.borrow_mut());
        for (name, attributes) in requests {
            let window = event_loop.create_window(attributes).map(Arc::new);
            if let Ok(window) = &window {
                self.windows.retain(|window| window.strong_count() > 0);
                self.windows.push(Arc::downgrade(window));
            }
            self.events.push(Event::Created { name, window });
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self
            .windows
            .iter()
            .filter_map(|window| window.upgrade())
            .find(|window| window.id() == id)
        else {
            return;
        };
        let time = self.clock.now().as_micros();
        let size = window.inner_size();
        let position = |at: PhysicalPosition<f64>| Position {
            x: at.x / f64::from(size.width.max(1)),
            y: at.y / f64::from(size.height.max(1)),
        };
        let change = match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => Change::Resized,
            WindowEvent::RedrawRequested => Change::Redraw,
            WindowEvent::CloseRequested => Change::CloseRequested,
            WindowEvent::Focused(false) => Change::Unfocused,
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !event.repeat => {
                self.keys = match event.state {
                    ElementState::Pressed => self.keys + 1,
                    ElementState::Released => self.keys.saturating_sub(1),
                };
                Change::Input(InputEvent::Keyboard {
                    event: Key {
                        time,
                        code: event.physical_key.to_scancode().unwrap_or(0),
                        count: self.keys,
                        state: event.state,
                    },
                })
            }
            WindowEvent::CursorMoved { position: at, .. } => {
                Change::Input(InputEvent::PointerMotionAbsolute {
                    event: Motion {
                        time,
                        position: position(at),
                    },
                })
            }
            WindowEvent::MouseWheel { delta, .. } => Change::Input(InputEvent::PointerAxis {
                event: Wheel { time, delta },
            }),
            WindowEvent::MouseInput { state, button, .. } => {
                let x11 = window
                    .window_handle()
                    .is_ok_and(|handle| matches!(handle.as_raw(), RawWindowHandle::Xlib(_)));
                Change::Input(InputEvent::PointerButton {
                    event: Button {
                        time,
                        code: button_code(button, x11),
                        state,
                    },
                })
            }
            WindowEvent::Touch(Touch {
                phase,
                location,
                id: finger,
                ..
            }) => {
                let event = Finger {
                    time,
                    position: position(location),
                    slot: Some(finger as u32).into(),
                };
                Change::Input(match phase {
                    TouchPhase::Started => InputEvent::TouchDown { event },
                    TouchPhase::Moved => InputEvent::TouchMotion { event },
                    TouchPhase::Ended => InputEvent::TouchUp { event },
                    TouchPhase::Cancelled => InputEvent::TouchCancel { event },
                })
            }
            _ => return,
        };
        self.events.push(Event::Changed(id, change));
    }
}

impl EventSource for Source {
    type Event = Event;
    type Metadata = ();
    type Ret = ();
    type Error = io::Error;

    const NEEDS_EXTRA_LIFECYCLE_EVENTS: bool = true;

    fn before_sleep(&mut self) -> calloop::Result<Option<(Readiness, Token)>> {
        // Requests to the host may have read events meanwhile, which nothing
        // would wake the loop for
        let (events, _) = self.dispatch();
        self.app.events = events;
        Ok(self
            .token
            .filter(|_| !self.app.events.is_empty())
            .map(|token| (Readiness::EMPTY, token)))
    }

    fn process_events<F>(
        &mut self,
        _: Readiness,
        _: Token,
        mut callback: F,
    ) -> Result<PostAction, Self::Error>
    where
        F: FnMut(Self::Event, &mut Self::Metadata) -> Self::Ret,
    {
        let (events, status) = self.dispatch();
        for event in events {
            callback(event, &mut ());
        }
        Ok(match status {
            PumpStatus::Continue => PostAction::Continue,
            PumpStatus::Exit(_) => PostAction::Remove,
        })
    }

    fn register(&mut self, poll: &mut Poll, factory: &mut TokenFactory) -> calloop::Result<()> {
        self.token = Some(factory.token());
        self.event_loop.register(poll, factory)
    }

    fn reregister(&mut self, poll: &mut Poll, factory: &mut TokenFactory) -> calloop::Result<()> {
        self.token = Some(factory.token());
        self.event_loop.reregister(poll, factory)
    }

    fn unregister(&mut self, poll: &mut Poll) -> calloop::Result<()> {
        self.token = None;
        self.event_loop.unregister(poll)
    }
}

/// The Linux code of a mouse button.
fn button_code(button: MouseButton, x11: bool) -> u32 {
    match button {
        MouseButton::Left => 0x110,
        MouseButton::Right => 0x111,
        MouseButton::Middle => 0x112,
        MouseButton::Forward => 0x115,
        MouseButton::Back => 0x116,
        // X11 counts the side buttons from 8, after those of the wheel
        MouseButton::Other(code) if x11 => 0x113 + u32::from(code).saturating_sub(8),
        MouseButton::Other(code) => code.into(),
    }
}

/// The input of the host desktop, which reaches Fluo through its windows
#[derive(Debug)]
pub(super) struct Host;

/// The host has one of each device, whichever window it is used on
#[derive(PartialEq, Eq, Hash)]
pub(super) struct HostDevice;

impl Device for HostDevice {
    fn id(&self) -> String {
        "host".into()
    }

    fn name(&self) -> String {
        "input of the host desktop".into()
    }

    fn has_capability(&self, capability: DeviceCapability) -> bool {
        matches!(
            capability,
            DeviceCapability::Keyboard | DeviceCapability::Pointer | DeviceCapability::Touch
        )
    }

    fn usb_id(&self) -> Option<(u32, u32)> {
        None
    }

    fn syspath(&self) -> Option<PathBuf> {
        None
    }
}

macro_rules! host_event {
    ($event:ty) => {
        impl input::Event<Host> for $event {
            fn time(&self) -> u64 {
                self.time
            }

            fn device(&self) -> HostDevice {
                HostDevice
            }
        }
    };
}

#[derive(Debug)]
pub(super) struct Key {
    time: u64,
    code: u32,
    count: u32,
    state: ElementState,
}

host_event!(Key);

impl KeyboardKeyEvent<Host> for Key {
    fn key_code(&self) -> Keycode {
        // XKB counts from 8
        (self.code + 8).into()
    }

    fn state(&self) -> KeyState {
        match self.state {
            ElementState::Pressed => KeyState::Pressed,
            ElementState::Released => KeyState::Released,
        }
    }

    fn count(&self) -> u32 {
        self.count
    }
}

/// Where something is, as a part of the window's size. It goes below 0 and
/// above 1 while a button that was pressed in the window is held outside it.
#[derive(Clone, Copy, Debug)]
struct Position {
    x: f64,
    y: f64,
}

macro_rules! host_position {
    ($event:ty) => {
        impl AbsolutePositionEvent<Host> for $event {
            fn x(&self) -> f64 {
                self.position.x
            }

            fn y(&self) -> f64 {
                self.position.y
            }

            fn x_transformed(&self, width: i32) -> f64 {
                self.position.x * f64::from(width)
            }

            fn y_transformed(&self, height: i32) -> f64 {
                self.position.y * f64::from(height)
            }
        }
    };
}

#[derive(Debug)]
pub(super) struct Motion {
    time: u64,
    position: Position,
}

host_event!(Motion);
host_position!(Motion);
impl PointerMotionAbsoluteEvent<Host> for Motion {}

#[derive(Debug)]
pub(super) struct Button {
    time: u64,
    code: u32,
    state: ElementState,
}

host_event!(Button);

impl PointerButtonEvent<Host> for Button {
    fn button_code(&self) -> u32 {
        self.code
    }

    fn state(&self) -> ButtonState {
        match self.state {
            ElementState::Pressed => ButtonState::Pressed,
            ElementState::Released => ButtonState::Released,
        }
    }
}

#[derive(Debug)]
pub(super) struct Wheel {
    time: u64,
    delta: MouseScrollDelta,
}

host_event!(Wheel);

impl PointerAxisEvent<Host> for Wheel {
    fn amount(&self, axis: Axis) -> Option<f64> {
        let MouseScrollDelta::PixelDelta(delta) = self.delta else {
            return None;
        };
        Some(match axis {
            Axis::Horizontal => -delta.x,
            Axis::Vertical => -delta.y,
        })
    }

    fn amount_v120(&self, axis: Axis) -> Option<f64> {
        let MouseScrollDelta::LineDelta(x, y) = self.delta else {
            return None;
        };
        Some(match axis {
            Axis::Horizontal => -f64::from(x) * 120.0,
            Axis::Vertical => -f64::from(y) * 120.0,
        })
    }

    fn source(&self) -> AxisSource {
        match self.delta {
            MouseScrollDelta::LineDelta(..) => AxisSource::Wheel,
            MouseScrollDelta::PixelDelta(_) => AxisSource::Continuous,
        }
    }

    fn relative_direction(&self, _: Axis) -> AxisRelativeDirection {
        // winit does not tell
        AxisRelativeDirection::Identical
    }
}

#[derive(Debug)]
pub(super) struct Finger {
    time: u64,
    position: Position,
    slot: TouchSlot,
}

host_event!(Finger);
host_position!(Finger);
impl TouchDownEvent<Host> for Finger {}
impl TouchMotionEvent<Host> for Finger {}
impl TouchUpEvent<Host> for Finger {}
impl TouchCancelEvent<Host> for Finger {}

impl TouchEvent<Host> for Finger {
    fn slot(&self) -> TouchSlot {
        self.slot
    }
}

impl InputBackend for Host {
    type Device = HostDevice;
    type KeyboardKeyEvent = Key;
    type PointerAxisEvent = Wheel;
    type PointerButtonEvent = Button;
    type PointerMotionEvent = UnusedEvent;
    type PointerMotionAbsoluteEvent = Motion;
    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = Finger;
    type TouchUpEvent = Finger;
    type TouchMotionEvent = Finger;
    type TouchCancelEvent = Finger;
    type TouchFrameEvent = UnusedEvent;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;
    type SwitchToggleEvent = UnusedEvent;
    type SpecialEvent = UnusedEvent;
}
