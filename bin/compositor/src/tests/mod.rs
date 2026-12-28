// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Window management driven by a real client and synthetic input, without rendering.

mod client;
mod idle;
mod input;
mod keyboard;
mod outputs;
mod session_lock;
mod shortcuts;

use std::{
    os::unix::net::UnixStream,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use fluo_backlight::Step;
use smithay::{
    backend::input::{
        AxisRelativeDirection, ButtonState, InputEvent, KeyState, Switch, SwitchState,
    },
    output::{Mode, Output},
    reexports::wayland_server::{Display, Resource},
    utils::{Logical, Point, Rectangle},
};
use wayland_protocols::xdg::{
    decoration::zv1::client::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
    shell::client::xdg_toplevel::{ResizeEdge, State},
};

use self::{
    client::{Client, Surface},
    input::Backend,
};
use crate::{
    edid::Monitor,
    handlers::ClientState,
    input::{BackendRequest, Positions, PowerKey},
    keybindings::Bindings,
    outputs::Screen,
    state::Aurora,
    window::{
        Layout, Window, animation,
        frame::{BORDER, BUTTON_WIDTH, TITLEBAR_HEIGHT},
    },
};

const LEFT: u32 = 0x110;
const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_TAB: u32 = 15;
const KEY_Q: u32 = 16;
const KEY_J: u32 = 36;
const KEY_L: u32 = 38;
const KEY_SHIFT: u32 = 42;
const KEY_M: u32 = 50;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;
const KEY_SCALE: u32 = 120;
const KEY_DASHBOARD: u32 = 204;
const KEY_ALL_APPLICATIONS: u32 = 580;
const KEY_CTRL: u32 = 29;
const KEY_A: u32 = 30;
const KEY_ALT: u32 = 56;
const KEY_F1: u32 = 59;
const KEY_F12: u32 = 88;
const KEY_LEFT: u32 = 105;
const KEY_POWER: u32 = 116;
const KEY_SLEEP: u32 = 142;
const KEY_SUSPEND: u32 = 205;
const KEY_BRIGHTNESSDOWN: u32 = 224;
const KEY_BRIGHTNESSUP: u32 = 225;
const KEY_META: u32 = 125;

/// A screen that was plugged in.
fn screen(name: &str, size: (i32, i32)) -> Screen {
    let monitor = Monitor {
        make: Some("Liri".into()),
        model: Some(name.into()),
        serial: Some(format!("{name}-serial")),
        size_mm: (300, 200),
        mode: None,
    };
    let output = monitor.output(name.into());
    let mode = Mode {
        size: size.into(),
        refresh: 60_000,
    };
    output.set_preferred(mode);
    output.change_current_state(Some(mode), None, None, None);
    Screen::new(output, monitor.serial)
}

struct Harness {
    display: Display<Aurora>,
    aurora: Aurora,
    client: Client,
    time: u32,
}

impl Harness {
    fn new() -> Self {
        Self::with_client(ClientState::default())
    }

    /// A harness whose client is trusted like the shell.
    fn shell() -> Self {
        Self::with_client(ClientState::shell())
    }

    fn with_client(client_state: ClientState) -> Self {
        Self::with_screens(client_state, &[("test", (1280, 720))])
    }

    /// A harness with screens of these names and sizes, from left to right.
    fn with_screens(client_state: ClientState, screens: &[(&str, (i32, i32))]) -> Self {
        let display = Display::new().unwrap();
        let mut aurora = Aurora::new(&display.handle()).unwrap();
        aurora.bindings = Bindings::installed(&[]);
        for (index, (name, size)) in screens.iter().enumerate() {
            aurora.screens.insert(index, screen(name, *size));
        }
        aurora.layout_screens();

        let mut harness = Self {
            display,
            aurora,
            client: Client::new(UnixStream::pair().unwrap().0),
            time: 0,
        };
        harness.connect(client_state);
        harness
    }

    fn output(&self, name: &str) -> Output {
        self.aurora.screens.find(name).unwrap().output.clone()
    }

    /// The first output, which starts where the desktop does.
    fn first(&self) -> Output {
        self.aurora.screens.iter().next().unwrap().output.clone()
    }

    fn input(&mut self, event: InputEvent<Backend>) {
        let first = self.aurora.screens.iter().next();
        let first = first.map(|screen| screen.output.clone());
        self.aurora
            .process_input(event, first.as_ref().map(Positions::Upright));
    }

    /// What the backend does before it draws.
    fn refresh(&mut self) {
        self.aurora.refresh_desktop(Duration::ZERO);
        self.roundtrip();
    }

    /// Replace the client with a new one, disconnecting the old one.
    fn connect(&mut self, client_state: ClientState) {
        let (server, socket) = UnixStream::pair().unwrap();
        self.display
            .handle()
            .insert_client(server, Arc::new(client_state))
            .unwrap();
        // Binding blocks on the server, so it runs while the server is dispatched
        let mut client = Client::new(socket);
        let binding = thread::spawn(move || {
            client.bind();
            client
        });
        while !binding.is_finished() {
            self.serve();
            thread::yield_now();
        }
        self.client = binding.join().unwrap();
        self.roundtrip();
    }

    fn serve(&mut self) {
        self.display.dispatch_clients(&mut self.aurora).unwrap();
        self.display.flush_clients().unwrap();
    }

    fn roundtrip(&mut self) {
        let qh = self.client.queue.as_ref().unwrap().handle();
        self.client.recorded.synced = false;
        self.client.connection.display().sync(&qh, ());
        while !self.client.recorded.synced {
            self.client.connection.flush().unwrap();
            self.serve();
            let queue = self.client.queue.as_mut().unwrap();
            if let Some(guard) = queue.prepare_read() {
                // Nothing to read yet is not an error here
                let _ = guard.read();
            }
            queue.dispatch_pending(&mut self.client.recorded).unwrap();
        }
    }

    /// Ack the latest configure and commit a buffer of the size it asked for.
    fn draw(&mut self, index: usize, surface: &Surface, preferred: (i32, i32)) {
        self.roundtrip();
        let toplevel = &mut self.client.recorded.toplevels[index];
        if let Some(serial) = toplevel.serial.take() {
            surface.xdg.ack_configure(serial);
        }
        let (width, height) = toplevel.size;
        let width = if width > 0 { width } else { preferred.0 };
        let height = if height > 0 { height } else { preferred.1 };
        let buffer = self.client.buffer(width, height);
        surface.surface.attach(Some(&buffer), 0, 0);
        surface.surface.commit();
        self.roundtrip();
    }

    fn open(&mut self, server_decorations: bool) -> (Surface, Window) {
        let index = self.client.recorded.toplevels.len();
        let surface = self.client.toplevel(server_decorations);
        self.draw(index, &surface, (400, 300));
        // Activation is configured after the first buffer
        self.draw(index, &surface, (400, 300));
        let title = format!("Window {index}");
        let window = self
            .aurora
            .windows
            .iter()
            .find(|window| window.title() == title)
            .unwrap()
            .clone();
        (surface, window)
    }

    fn geometry(&self, window: &Window) -> Rectangle<i32, Logical> {
        self.aurora.space.element_geometry(window).unwrap()
    }

    fn motion(&mut self, location: impl Into<Point<i32, Logical>>) {
        let location = location.into();
        self.time += 1000;
        self.input(InputEvent::PointerMotionAbsolute {
            event: input::Motion {
                x: location.x as f64,
                y: location.y as f64,
                time: self.time,
            },
        });
    }

    fn relative_motion(&mut self, by: (f64, f64)) {
        self.time += 1000;
        self.input(InputEvent::PointerMotion {
            event: input::RelativeMotion {
                dx: by.0,
                dy: by.1,
                time: self.time,
            },
        });
    }

    fn pointer_location(&self) -> Point<f64, Logical> {
        self.aurora.seat.get_pointer().unwrap().current_location()
    }

    fn button(&mut self, state: ButtonState) {
        self.time += 1;
        self.input(InputEvent::PointerButton {
            event: input::Button {
                code: LEFT,
                state,
                time: self.time,
            },
        });
    }

    fn click(&mut self, location: impl Into<Point<i32, Logical>>) {
        self.motion(location);
        self.button(ButtonState::Pressed);
        self.button(ButtonState::Released);
        self.roundtrip();
    }

    fn drag(&mut self, from: Point<i32, Logical>, by: (i32, i32)) {
        self.motion(from);
        self.button(ButtonState::Pressed);
        self.motion(from + Point::from(by));
        self.button(ButtonState::Released);
        self.roundtrip();
    }

    /// Send a touch event for the only finger, and the frame ending it.
    fn touch(
        &mut self,
        event: fn(input::Touch) -> InputEvent<Backend>,
        location: impl Into<Point<i32, Logical>>,
    ) {
        let location = location.into();
        self.time += 1;
        let time = self.time;
        let touch = || input::Touch {
            x: location.x as f64,
            y: location.y as f64,
            time,
        };
        self.input(event(touch()));
        self.input(InputEvent::TouchFrame { event: touch() });
    }

    fn scroll(&mut self, direction: AxisRelativeDirection) {
        self.time += 1;
        self.input(InputEvent::PointerAxis {
            event: input::Wheel {
                direction,
                time: self.time,
            },
        });
        self.roundtrip();
    }

    fn key(&mut self, code: u32, state: KeyState) {
        self.time += 1;
        self.input(InputEvent::Keyboard {
            event: input::Key {
                code,
                state,
                time: self.time,
            },
        });
    }

    fn switch(&mut self, switch: Switch, state: SwitchState) {
        self.time += 1;
        self.input(InputEvent::SwitchToggle {
            event: input::SwitchToggle {
                switch,
                state,
                time: self.time,
            },
        });
    }

    fn shortcut(&mut self, modifier: u32, key: u32) {
        self.key(modifier, KeyState::Pressed);
        self.key(key, KeyState::Pressed);
        self.key(key, KeyState::Released);
        self.key(modifier, KeyState::Released);
        self.roundtrip();
    }

    /// Center of a titlebar button, counted from the right.
    fn titlebar_button(&self, window: &Window, index: i32) -> Point<i32, Logical> {
        let frame = self.geometry(window);
        frame.loc
            + Point::from((
                frame.size.w - BORDER - index * BUTTON_WIDTH - BUTTON_WIDTH / 2,
                BORDER + TITLEBAR_HEIGHT / 2,
            ))
    }
}

const CLOSE: i32 = 0;
const MAXIMIZE: i32 = 1;
const MINIMIZE: i32 = 2;

#[test]
fn server_side_decorations_surround_the_client() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(true);

    let toplevel = &harness.client.recorded.toplevels[0];
    assert_eq!(toplevel.mode, Some(DecorationMode::ServerSide));
    assert!(toplevel.states.contains(&State::Activated));
    assert!(window.is_decorated());
    let size = (400 + 2 * BORDER, 300 + TITLEBAR_HEIGHT + 2 * BORDER);
    assert_eq!(harness.geometry(&window).size, size.into());
}

#[test]
fn clients_are_told_when_scrolling_is_inverted() {
    use wayland_client::protocol::wl_pointer::AxisRelativeDirection as Told;

    let mut harness = Harness::new();
    let (_surface, window) = harness.open(false);
    harness.motion(harness.geometry(&window).loc + Point::from((10, 10)));

    harness.scroll(AxisRelativeDirection::Inverted);
    harness.scroll(AxisRelativeDirection::Identical);

    assert_eq!(
        harness.client.recorded.scroll_directions,
        [Told::Inverted, Told::Identical]
    );
}

#[test]
fn client_side_decorations_add_nothing() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(false);
    assert!(!window.is_decorated());
    assert_eq!(harness.geometry(&window).size, (400, 300).into());
}

#[test]
fn a_client_may_switch_to_its_own_decorations() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(true);
    let decoration = surface.decoration.as_ref().unwrap();
    decoration.set_mode(DecorationMode::ClientSide);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(
        harness.client.recorded.toplevels[0].mode,
        Some(DecorationMode::ClientSide)
    );
    assert!(!window.is_decorated());
}

#[test]
fn maximize_button_fills_the_area_left_by_panels_and_restores() {
    let mut harness = Harness::new();
    let (panel, _layer) = harness.client.panel(48);
    harness.roundtrip();
    let buffer = harness.client.buffer(1280, 48);
    panel.attach(Some(&buffer), 0, 0);
    panel.commit();
    harness.roundtrip();

    let (surface, window) = harness.open(true);
    let floating = harness.geometry(&window);

    harness.click(harness.titlebar_button(&window, MAXIMIZE));
    harness.draw(0, &surface, (400, 300));
    assert!(
        harness.client.recorded.toplevels[0]
            .states
            .contains(&State::Maximized)
    );
    let maximized = Rectangle::new((0, 0).into(), (1280, 720 - 48).into());
    assert_eq!(harness.geometry(&window), maximized);

    harness.click(harness.titlebar_button(&window, MAXIMIZE));
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window), floating);
}

#[test]
fn dragging_the_titlebar_moves_the_window() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(true);
    let before = harness.geometry(&window).loc;
    harness.drag(before + Point::from((50, 20)), (100, 60));
    assert_eq!(
        harness.geometry(&window).loc,
        before + Point::from((100, 60))
    );
}

#[test]
fn a_mouse_moves_the_pointer_within_the_output() {
    let mut harness = Harness::new();
    harness.motion((100, 100));
    harness.relative_motion((25.5, -40.0));
    assert_eq!(harness.pointer_location(), Point::from((125.5, 60.0)));
    harness.relative_motion((-500.0, 5000.0));
    assert_eq!(harness.pointer_location(), Point::from((0.0, 719.0)));
}

#[test]
fn a_mouse_drags_the_titlebar() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(true);
    let before = harness.geometry(&window).loc;
    harness.motion(before + Point::from((50, 20)));
    harness.button(ButtonState::Pressed);
    harness.relative_motion((60.0, 0.0));
    harness.relative_motion((40.0, 30.0));
    harness.button(ButtonState::Released);
    harness.roundtrip();
    assert_eq!(
        harness.geometry(&window).loc,
        before + Point::from((100, 30))
    );
}

#[test]
fn dragging_the_left_border_keeps_the_right_edge() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(true);
    let before = harness.geometry(&window);
    harness.drag(before.loc + Point::from((-2, 150)), (-20, 0));
    harness.draw(0, &surface, (400, 300));
    harness.draw(0, &surface, (400, 300));

    let after = harness.geometry(&window);
    assert_eq!(after.size.w, before.size.w + 20);
    assert_eq!(after.loc.x, before.loc.x - 20);
    assert_eq!(after.loc.x + after.size.w, before.loc.x + before.size.w);
}

#[test]
fn close_button_acts_only_when_released_over_it() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(true);

    harness.motion(harness.titlebar_button(&window, CLOSE));
    harness.button(ButtonState::Pressed);
    harness.motion((900, 600));
    harness.button(ButtonState::Released);
    harness.roundtrip();
    assert!(!harness.client.recorded.toplevels[0].closed);

    harness.click(harness.titlebar_button(&window, CLOSE));
    assert!(harness.client.recorded.toplevels[0].closed);
}

#[test]
fn minimizing_focuses_the_next_window_and_restoring_keeps_the_place() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(true);
    let (_second_surface, second) = harness.open(true);
    assert!(second.is_activated() && !first.is_activated());
    let place = harness.geometry(&second);

    harness.click(harness.titlebar_button(&second, MINIMIZE));
    assert!(second.state().minimized);
    assert!(harness.aurora.space.element_geometry(&second).is_none());
    assert!(first.is_activated());

    harness.aurora.activate_window(&second);
    harness.roundtrip();
    assert_eq!(harness.geometry(&second), place);
    assert!(second.is_activated());
}

#[test]
fn windows_are_minimized_into_the_icon_given_by_the_task_bar() {
    let mut harness = Harness::new();
    let (panel, _layer) = harness.client.panel(48);
    harness.roundtrip();
    let buffer = harness.client.buffer(1280, 48);
    panel.attach(Some(&buffer), 0, 0);
    panel.commit();
    harness.client.watch_toplevels();
    let (_surface, window) = harness.open(true);

    let unknown = Rectangle::new((616, 672).into(), (48, 48).into());
    assert_eq!(harness.aurora.icon_area(&window), unknown);

    let handle = harness.client.recorded.handles[0].clone();
    handle.set_rectangle(&panel, 100, 4, 40, 40);
    harness.roundtrip();
    let icon = Rectangle::new((100, 676).into(), (40, 40).into());
    assert_eq!(harness.aurora.icon_area(&window), icon);

    handle.set_minimized();
    harness.roundtrip();
    assert_eq!(window.state().animation.map(|a| a.icon), Some(icon));
    assert!(harness.aurora.is_animating());
    harness
        .aurora
        .finish_animations(Instant::now() + animation::DURATION);
    assert!(!harness.aurora.is_animating());

    handle.set_rectangle(&panel, 0, 0, 0, 0);
    harness.roundtrip();
    assert_eq!(harness.aurora.icon_area(&window), unknown);
}

#[test]
fn minimizing_the_only_window_deactivates_it() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(true);
    surface.toplevel.set_minimized();
    harness.roundtrip();
    assert!(window.state().minimized && !window.is_activated());
    assert!(
        !harness.client.recorded.toplevels[0]
            .states
            .contains(&State::Activated)
    );
}

#[test]
fn minimizing_takes_dialogs_along() {
    let mut harness = Harness::new();
    let (parent_surface, parent) = harness.open(true);
    let (dialog_surface, dialog) = harness.open(true);
    dialog_surface
        .toplevel
        .set_parent(Some(&parent_surface.toplevel));
    harness.roundtrip();

    parent_surface.toplevel.set_minimized();
    harness.roundtrip();
    assert!(parent.state().minimized && dialog.state().minimized);

    // Restoring the dialog brings its parent back below it
    harness.aurora.activate_window(&dialog);
    harness.roundtrip();
    assert!(!parent.state().minimized && !dialog.state().minimized);
    assert!(dialog.is_activated());
    assert!(harness.aurora.space.elements().next_back() == Some(&dialog));
}

#[test]
fn alt_tab_does_not_restore_the_windows_it_passes_over() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(true);
    let (_second_surface, second) = harness.open(true);
    let (_third_surface, third) = harness.open(true);
    harness.aurora.minimize_window(&second);
    harness.roundtrip();

    harness.key(KEY_ALT, KeyState::Pressed);
    harness.key(KEY_TAB, KeyState::Pressed);
    harness.key(KEY_TAB, KeyState::Released);
    assert!(!second.state().minimized);
    harness.key(KEY_TAB, KeyState::Pressed);
    harness.key(KEY_TAB, KeyState::Released);
    harness.key(KEY_ALT, KeyState::Released);
    harness.roundtrip();

    assert!(second.state().minimized);
    assert!(first.is_activated() && !third.is_activated());
}

#[test]
fn a_minimized_window_can_be_maximized_and_floated_again() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(true);
    let floating = harness.geometry(&window);

    harness.aurora.minimize_window(&window);
    harness.aurora.set_layout(&window, Layout::Maximized);
    harness.aurora.activate_window(&window);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window).loc, (0, 0).into());

    harness.aurora.minimize_window(&window);
    harness.aurora.set_layout(&window, Layout::Floating);
    harness.aurora.activate_window(&window);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window), floating);
}

#[test]
fn alt_tab_switches_windows_without_leaking_the_key() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(true);
    let (_second_surface, second) = harness.open(true);

    harness.shortcut(KEY_ALT, KEY_TAB);
    assert!(first.is_activated());
    harness.shortcut(KEY_ALT, KEY_TAB);
    assert!(second.is_activated());
    assert!(!harness.client.recorded.keys.contains(&KEY_TAB));

    harness.key(KEY_A, KeyState::Pressed);
    harness.key(KEY_A, KeyState::Released);
    harness.roundtrip();
    assert!(harness.client.recorded.keys.contains(&KEY_A));
}

/// Press and release Ctrl and Alt with a key, which no client may see.
fn console_key(harness: &mut Harness, key: u32) {
    harness.key(KEY_CTRL, KeyState::Pressed);
    harness.key(KEY_ALT, KeyState::Pressed);
    harness.key(key, KeyState::Pressed);
    harness.key(key, KeyState::Released);
    harness.key(KEY_ALT, KeyState::Released);
    harness.key(KEY_CTRL, KeyState::Released);
    harness.roundtrip();
}

#[test]
fn console_and_brightness_keys_ask_the_backend_without_leaking() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(true);

    console_key(&mut harness, KEY_F1);
    console_key(&mut harness, KEY_F12);
    for key in [KEY_BRIGHTNESSUP, KEY_BRIGHTNESSDOWN] {
        harness.key(key, KeyState::Pressed);
        harness.key(key, KeyState::Released);
    }
    harness.roundtrip();
    assert_eq!(
        harness.aurora.backend_requests,
        [
            BackendRequest::SwitchVt(1),
            BackendRequest::SwitchVt(12),
            BackendRequest::Brightness(Step::Up),
            BackendRequest::Brightness(Step::Down),
        ]
    );
    for key in [KEY_F1, KEY_F12, KEY_BRIGHTNESSUP, KEY_BRIGHTNESSDOWN] {
        assert!(!harness.client.recorded.keys.contains(&key), "{key}");
    }

    // Other keys, with the same modifiers, are clients' business
    harness.aurora.backend_requests.clear();
    console_key(&mut harness, KEY_A);
    assert!(harness.aurora.backend_requests.is_empty());
}

#[test]
fn power_keys_ask_the_backend_without_leaking() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(true);

    for key in [KEY_POWER, KEY_SLEEP, KEY_SUSPEND] {
        harness.key(key, KeyState::Pressed);
        harness.key(key, KeyState::Released);
    }
    harness.roundtrip();
    // logind's suspend key is KEY_SLEEP, and its hibernate key KEY_SUSPEND
    assert_eq!(
        harness.aurora.backend_requests,
        [
            BackendRequest::PowerKey(PowerKey::Power),
            BackendRequest::PowerKeyReleased(PowerKey::Power),
            BackendRequest::PowerKey(PowerKey::Suspend),
            BackendRequest::PowerKeyReleased(PowerKey::Suspend),
            BackendRequest::PowerKey(PowerKey::Hibernate),
            BackendRequest::PowerKeyReleased(PowerKey::Hibernate),
        ]
    );
    for key in [KEY_POWER, KEY_SLEEP, KEY_SUSPEND] {
        assert!(!harness.client.recorded.keys.contains(&key), "{key}");
    }
}

#[test]
fn the_lid_asks_the_backend() {
    let mut harness = Harness::new();
    harness.switch(Switch::Lid, SwitchState::On);
    harness.switch(Switch::Lid, SwitchState::Off);
    // Other switches are not the lid
    harness.switch(Switch::TabletMode, SwitchState::On);
    assert_eq!(
        harness.aurora.backend_requests,
        [
            BackendRequest::Lid { closed: true },
            BackendRequest::Lid { closed: false },
        ]
    );
}

#[test]
fn a_held_power_key_asks_once() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(true);

    for _ in 0..3 {
        harness.key(KEY_POWER, KeyState::Pressed);
    }
    harness.key(KEY_POWER, KeyState::Released);
    harness.roundtrip();
    assert_eq!(
        harness.aurora.backend_requests,
        [
            BackendRequest::PowerKey(PowerKey::Power),
            BackendRequest::PowerKeyReleased(PowerKey::Power),
        ]
    );

    // The next press is a new one
    harness.key(KEY_POWER, KeyState::Pressed);
    harness.key(KEY_POWER, KeyState::Released);
    assert_eq!(harness.aurora.backend_requests.len(), 4);
    assert!(!harness.client.recorded.keys.contains(&KEY_POWER));
}

#[test]
fn super_left_tiles_to_half_the_output() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(true);
    harness.shortcut(KEY_META, KEY_LEFT);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(window.state().layout, Layout::TiledLeft);
    assert_eq!(
        harness.geometry(&window),
        Rectangle::new((0, 0).into(), (640, 720).into())
    );
}

#[test]
fn client_decorated_windows_move_and_resize_on_request() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(false);
    let seat = harness.client.seat.clone().unwrap();
    let before = harness.geometry(&window).loc;

    harness.motion(before + Point::from((50, 10)));
    harness.button(ButtonState::Pressed);
    harness.roundtrip();
    let serial = harness.client.recorded.button_serial.unwrap();
    surface.toplevel._move(&seat, serial);
    harness.roundtrip();
    harness.motion(before + Point::from((80, 50)));
    harness.button(ButtonState::Released);
    harness.roundtrip();
    assert_eq!(
        harness.geometry(&window).loc,
        before + Point::from((30, 40))
    );

    let moved = harness.geometry(&window).loc;
    harness.motion(moved + Point::from((399, 299)));
    harness.button(ButtonState::Pressed);
    harness.roundtrip();
    let serial = harness.client.recorded.button_serial.unwrap();
    surface
        .toplevel
        .resize(&seat, serial, ResizeEdge::BottomRight);
    harness.roundtrip();
    harness.motion(moved + Point::from((449, 329)));
    harness.button(ButtonState::Released);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window).size, (450, 330).into());
}

#[test]
fn destroying_a_window_returns_focus() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(true);
    let (second, _) = harness.open(true);
    second.decoration.as_ref().unwrap().destroy();
    second.toplevel.destroy();
    second.xdg.destroy();
    second.surface.destroy();
    harness.roundtrip();
    assert_eq!(harness.aurora.windows.len(), 1);
    assert!(first.is_activated());
}

#[test]
fn a_surface_can_be_committed_after_its_layer_role_is_destroyed() {
    let mut harness = Harness::new();
    let (panel, layer) = harness.client.panel(48);
    harness.roundtrip();
    let buffer = harness.client.buffer(1280, 48);
    panel.attach(Some(&buffer), 0, 0);
    panel.commit();
    harness.roundtrip();

    // What Qt does when it hides or destroys a layer shell window
    layer.destroy();
    panel.attach(None, 0, 0);
    panel.commit();
    harness.roundtrip();

    // The surface can take the role again, with nothing left over from before
    let _layer = harness.client.overlay(&panel);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.layer_size, (1280, 720));
}

#[test]
fn a_panel_popup_borrows_the_keyboard_from_the_window() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(true);
    let (panel_surface, panel) = harness.client.panel(40);
    harness.roundtrip();
    let buffer = harness.client.buffer(1280, 40);
    panel_surface.attach(Some(&buffer), 0, 0);
    panel_surface.commit();
    harness.roundtrip();

    // Twice, so that nothing of the first popup gets in the way of the second
    for _ in 0..2 {
        harness.click((640, 700));
        let serial = harness.client.recorded.button_serial.unwrap();
        let popup = harness.client.panel_popup(&panel, serial);
        harness.roundtrip();

        let keyboard = harness.aurora.seat.get_keyboard().unwrap();
        assert!(keyboard.is_grabbed());
        assert_ne!(keyboard.current_focus(), window.surface());
        assert!(window.is_activated());

        popup.destroy();
        harness.roundtrip();
        harness.aurora.popups.cleanup();

        assert!(!keyboard.is_grabbed());
        assert_eq!(keyboard.current_focus(), window.surface());
    }
}

#[test]
fn alt_tab_dismisses_a_panel_popup_and_switches() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(true);
    let (_second_surface, second) = harness.open(true);
    let (panel_surface, panel) = harness.client.panel(40);
    harness.roundtrip();
    let buffer = harness.client.buffer(1280, 40);
    panel_surface.attach(Some(&buffer), 0, 0);
    panel_surface.commit();
    harness.roundtrip();
    harness.click((640, 700));
    let serial = harness.client.recorded.button_serial.unwrap();
    let popup = harness.client.panel_popup(&panel, serial);
    harness.roundtrip();

    harness.shortcut(KEY_ALT, KEY_TAB);

    let keyboard = harness.aurora.seat.get_keyboard().unwrap();
    assert_eq!(harness.client.recorded.dismissed_popups, 1);
    assert!(!keyboard.is_grabbed());
    assert_eq!(keyboard.current_focus(), first.surface());
    assert!(first.is_activated());
    assert!(!second.is_activated());

    // The client destroys the dismissed popup afterwards
    popup.destroy();
    harness.roundtrip();
    assert_eq!(keyboard.current_focus(), first.surface());
}

#[test]
fn alt_tab_dismisses_a_menu_with_its_submenu() {
    let mut harness = Harness::new();
    let (_first_surface, first) = harness.open(false);
    let (second_surface, second) = harness.open(false);
    let location = harness.geometry(&second).loc + Point::from((50, 50));
    harness.click(location);
    let serial = harness.client.recorded.button_serial.unwrap();
    let menu = harness.client.menu(&second_surface.xdg, serial);
    harness.roundtrip();
    let _submenu = harness.client.menu(&menu.xdg, serial);
    harness.roundtrip();
    let keyboard = harness.aurora.seat.get_keyboard().unwrap();
    assert!(keyboard.is_grabbed());

    harness.shortcut(KEY_ALT, KEY_TAB);

    assert_eq!(harness.client.recorded.dismissed_popups, 2);
    assert!(!keyboard.is_grabbed());
    assert_eq!(keyboard.current_focus(), first.surface());
}

/// Whether the keyboard is grabbed by a menu and focused on it.
fn holds_keyboard(harness: &Harness, menu: &client::Popup) -> bool {
    let keyboard = harness.aurora.seat.get_keyboard().unwrap();
    let focus = keyboard
        .current_focus()
        .map(|focus| focus.id().protocol_id());
    keyboard.is_grabbed() && focus == Some(menu.surface_id())
}

// Submenus opened by hovering reuse the serial of the click that opened the menu
#[test]
fn submenus_sharing_a_serial_keep_the_keyboard() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(false);
    harness.click(harness.geometry(&window).loc + Point::from((50, 50)));
    let serial = harness.client.recorded.button_serial.unwrap();

    let menu = harness.client.menu(&surface.xdg, serial);
    harness.roundtrip();
    assert!(holds_keyboard(&harness, &menu));
    let submenu = harness.client.menu(&menu.xdg, serial);
    harness.roundtrip();
    assert!(holds_keyboard(&harness, &submenu));
    let nested = harness.client.menu(&submenu.xdg, serial);
    harness.roundtrip();
    assert!(holds_keyboard(&harness, &nested));

    // Closing a submenu hands the keyboard back to its parent
    nested.destroy();
    harness.roundtrip();
    harness.aurora.popups.cleanup();
    harness.key(KEY_A, KeyState::Pressed);
    harness.key(KEY_A, KeyState::Released);
    assert!(holds_keyboard(&harness, &submenu));
}
