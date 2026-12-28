// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Several screens: where things go, which one the user is at, and changes to
//! them.

use smithay::utils::Transform as ServerTransform;
use wayland_client::{Proxy, protocol::wl_output::Transform};
use wayland_protocols_wlr::output_management::v1::client::zwlr_output_configuration_v1::ZwlrOutputConfigurationV1;

use super::{client::Configured, *};
use crate::{
    handlers::ScreenBackend,
    outputs::{ScreenState, output_scale},
    setups::Setups,
};

const LEFT_SCREEN: &str = "eDP-1";
const RIGHT_SCREEN: &str = "DP-1";
const KEY_ENTER: u32 = 28;

fn two_screens(client_state: ClientState) -> Harness {
    let screens = [(LEFT_SCREEN, (1280, 720)), (RIGHT_SCREEN, (1920, 1080))];
    let mut harness = Harness::with_screens(client_state, &screens);
    harness.client.bind_outputs();
    harness.roundtrip();
    harness
}

impl Harness {
    fn active(&self) -> String {
        self.aurora.active_output().unwrap().name()
    }

    fn window_output(&self, window: &Window) -> String {
        self.aurora.output_for_window(window).unwrap().name()
    }

    fn focus(&self) -> Option<u32> {
        let focus = self.aurora.seat.get_keyboard().unwrap().current_focus();
        focus.map(|surface| surface.id().protocol_id())
    }

    fn unplug(&mut self, name: &str) {
        let display = self.aurora.display.clone();
        self.aurora.screens.remove(&display, name);
        self.aurora.recall_setup(&[]);
        self.aurora.layout_screens();
        self.roundtrip();
    }

    fn plug(&mut self, index: usize, name: &str, size: (i32, i32)) {
        self.aurora.screens.insert(index, screen(name, size));
        self.aurora.recall_setup(&[name.into()]);
        self.aurora.layout_screens();
        // The client learns of the global first
        self.roundtrip();
        self.client.bind_outputs();
        self.roundtrip();
    }
}

#[test]
fn a_mouse_goes_from_one_screen_to_the_next() {
    let mut harness = two_screens(ClientState::default());
    let at = |harness: &Harness| {
        let location = harness.pointer_location();
        (location.x, location.y)
    };
    // It starts in the middle of the first one
    assert_eq!(at(&harness), (640.0, 360.0));
    harness.relative_motion((700.0, 0.0));
    assert_eq!(at(&harness), (1340.0, 360.0));
    // The second one is taller, and there is nothing below the first
    harness.relative_motion((0.0, 600.0));
    assert_eq!(at(&harness), (1340.0, 960.0));
    harness.relative_motion((-100.0, 0.0));
    assert_eq!(at(&harness), (1280.0, 960.0));
    harness.relative_motion((5000.0, 5000.0));
    assert_eq!(at(&harness), (3199.0, 1079.0));
}

#[test]
fn windows_open_and_are_arranged_where_the_user_is() {
    let mut harness = two_screens(ClientState::default());
    harness.motion((2000, 500));
    let (surface, window) = harness.open(true);
    assert_eq!(harness.window_output(&window), RIGHT_SCREEN);
    assert!(harness.geometry(&window).loc.x >= 1280);

    // Arranged on its own screen, wherever the user is by then
    harness.motion((100, 100));
    surface.toplevel.set_maximized();
    harness.draw(0, &surface, (400, 300));
    let right = Rectangle::new((1280, 0).into(), (1920, 1080).into());
    assert_eq!(harness.geometry(&window), right);
    surface.toplevel.set_fullscreen(None);
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window), right);

    let (_surface, other) = harness.open(true);
    assert_eq!(harness.window_output(&other), LEFT_SCREEN);
}

#[test]
fn a_window_can_ask_for_the_screen_to_cover() {
    let mut harness = two_screens(ClientState::default());
    let (surface, window) = harness.open(true);
    let floating = harness.geometry(&window);
    let right = harness.client.output(RIGHT_SCREEN);
    surface.toplevel.set_fullscreen(Some(&right));
    harness.draw(0, &surface, (400, 300));
    let screen = Rectangle::new((1280, 0).into(), (1920, 1080).into());
    assert_eq!(harness.geometry(&window), screen);
    // Only the panels of the screen it covers are below it
    let on = |harness: &Harness, name| {
        let output = harness.output(name);
        harness.aurora.fullscreen_window(&output).is_some()
    };
    assert!(on(&harness, RIGHT_SCREEN) && !on(&harness, LEFT_SCREEN));

    // It goes back to the screen it came from
    surface.toplevel.unset_fullscreen();
    harness.draw(0, &surface, (400, 300));
    assert_eq!(harness.geometry(&window), floating);
}

#[test]
fn a_window_can_ask_for_a_screen_before_it_is_shown() {
    let mut harness = two_screens(ClientState::default());
    let surface = harness.client.toplevel(true);
    let right = harness.client.output(RIGHT_SCREEN);
    surface.toplevel.set_fullscreen(Some(&right));
    harness.draw(0, &surface, (400, 300));
    harness.draw(0, &surface, (400, 300));
    let window = harness.aurora.windows[0].clone();
    assert_eq!(harness.geometry(&window).loc, (1280, 0).into());
    assert_eq!(harness.geometry(&window).size, (1920, 1080).into());
}

#[test]
fn dragging_a_window_takes_it_to_another_screen() {
    let mut harness = two_screens(ClientState::default());
    harness.client.watch_toplevels();
    harness.roundtrip();
    let (_surface, window) = harness.open(true);
    harness.refresh();
    let grip = harness.geometry(&window).loc + Point::from((60, 20));
    harness.drag(grip, (1500, 100));
    assert_eq!(harness.window_output(&window), RIGHT_SCREEN);
    harness.refresh();

    // Task bars follow it
    let handle = harness.client.recorded.handles[0].id();
    let left = harness.client.output(LEFT_SCREEN).id();
    let right = harness.client.output(RIGHT_SCREEN).id();
    let told = |output: &_, enter| {
        let told = (handle.clone(), Clone::clone(output), enter);
        harness.client.recorded.handle_outputs.contains(&told)
    };
    assert!(told(&right, true) && told(&left, false));
    assert!(!told(&right, false));
}

#[test]
fn panels_reserve_only_their_own_screen() {
    let mut harness = two_screens(ClientState::default());
    let right = harness.client.output(RIGHT_SCREEN);
    let (_panel, _layer) = harness.client.panel_on(Some(&right), 48);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.layer_size, (1920, 48));
    let height = |harness: &Harness, name| {
        let output = harness.output(name);
        harness.aurora.work_area(&output).unwrap().size.h
    };
    assert_eq!(height(&harness, LEFT_SCREEN), 720);
    assert_eq!(height(&harness, RIGHT_SCREEN), 1080 - 48);

    // One that does not say goes where the user is
    harness.motion((2000, 500));
    let (_panel, _layer) = harness.client.panel(20);
    harness.roundtrip();
    assert_eq!(height(&harness, RIGHT_SCREEN), 1080 - 68);
}

#[test]
fn windows_are_minimized_into_the_task_bar_of_their_own_screen() {
    let mut harness = two_screens(ClientState::default());
    harness.client.watch_toplevels();
    let (_surface, window) = harness.open(true);
    let handle = harness.client.recorded.handles[0].clone();
    // The task bar of each screen tells where its own icon is
    let bars = [(LEFT_SCREEN, 1280), (RIGHT_SCREEN, 1920)].map(|(name, width)| {
        let output = harness.client.output(name);
        let (panel, layer) = harness.client.panel_on(Some(&output), 48);
        harness.roundtrip();
        let buffer = harness.client.buffer(width, 48);
        panel.attach(Some(&buffer), 0, 0);
        panel.commit();
        handle.set_rectangle(&panel, 100, 4, 40, 40);
        harness.roundtrip();
        (panel, layer)
    });
    let left = Rectangle::new((100, 676).into(), (40, 40).into());
    let right = Rectangle::new((1380, 1036).into(), (40, 40).into());
    let icon = |window: &Window| window.state().animation.map(|animation| animation.icon);
    let seat = harness.client.seat.clone().unwrap();

    // Whichever task bar is clicked, and whichever told its icon last
    for bar in [(120, 690), (1400, 1050)] {
        harness.click(bar);
        handle.set_minimized();
        harness.roundtrip();
        assert_eq!(icon(&window), Some(left));
        harness.click(bar);
        handle.activate(&seat);
        harness.roundtrip();
        assert_eq!(icon(&window), Some(left));
    }
    harness.aurora.move_window(&window, (2000, 100).into());
    harness.aurora.minimize_window(&window);
    assert_eq!(icon(&window), Some(right));
    harness.aurora.activate_window(&window);

    // Without one on its own screen, it is the only one there is
    harness.aurora.move_window(&window, (100, 100).into());
    bars[0].1.destroy();
    bars[0].0.destroy();
    harness.roundtrip();
    harness.aurora.minimize_window(&window);
    assert_eq!(icon(&window), Some(right));
}

#[test]
fn popups_stay_on_the_screen_of_their_window() {
    let mut harness = two_screens(ClientState::default());
    let (surface, window) = harness.open(false);
    // Near the right edge of the first screen
    let near = Point::from((1270, 100));
    harness.aurora.move_window(&window, near);
    harness.aurora.raise_window(&window);
    assert_eq!(harness.window_output(&window), RIGHT_SCREEN);
    harness.aurora.move_window(&window, (1000, 100).into());
    assert_eq!(harness.window_output(&window), LEFT_SCREEN);
    harness.click((1010, 110));
    let serial = harness.client.recorded.button_serial.unwrap();
    let menu = harness.client.menu(&surface.xdg, serial);
    harness.roundtrip();
    let popup = harness
        .aurora
        .xdg_shell
        .popup_surfaces()
        .iter()
        .find(|popup| popup.wl_surface().id().protocol_id() == menu.surface_id())
        .unwrap()
        .clone();
    let geometry = popup.with_pending_state(|state| state.geometry);
    assert!(1000 + geometry.loc.x + geometry.size.w <= 1280);
}

#[test]
fn the_active_output_is_the_one_last_interacted_with() {
    let mut harness = two_screens(ClientState::shell());
    assert_eq!(harness.active(), LEFT_SCREEN);
    let (_left, left) = harness.open(true);
    harness.motion((2000, 500));
    assert_eq!(harness.active(), RIGHT_SCREEN);
    let (_right, _) = harness.open(true);

    // The keyboard goes to the window on the first screen, and the pointer
    // stays where it is
    harness.shortcut(KEY_ALT, KEY_TAB);
    assert!(harness.aurora.active_window() == Some(left));
    assert_eq!(harness.active(), LEFT_SCREEN);
    harness.refresh();
    assert_eq!(harness.active(), LEFT_SCREEN);
    // Until it moves
    harness.relative_motion((1.0, 0.0));
    assert_eq!(harness.active(), RIGHT_SCREEN);

    // Without the pointer
    harness.touch(|event| InputEvent::TouchDown { event }, (100, 100));
    assert_eq!(harness.active(), LEFT_SCREEN);
    harness.touch(|event| InputEvent::TouchUp { event }, (100, 100));
    assert_eq!(harness.active(), LEFT_SCREEN);

    harness.roundtrip();
    assert_eq!(
        harness.client.recorded.active_outputs,
        [
            LEFT_SCREEN,
            RIGHT_SCREEN,
            LEFT_SCREEN,
            RIGHT_SCREEN,
            LEFT_SCREEN
        ]
    );
}

#[test]
fn applications_do_not_change_the_active_output() {
    let mut harness = two_screens(ClientState::default());
    let (surface, _) = harness.open(true);
    let right = harness.client.output(RIGHT_SCREEN);
    surface.toplevel.set_fullscreen(Some(&right));
    harness.draw(0, &surface, (400, 300));
    harness.refresh();
    assert_eq!(harness.active(), LEFT_SCREEN);
}

#[test]
fn a_task_bar_changes_the_active_output() {
    let mut harness = two_screens(ClientState::default());
    harness.client.watch_toplevels();
    harness.motion((2000, 500));
    harness.open(true);
    harness.motion((100, 100));
    assert_eq!(harness.active(), LEFT_SCREEN);
    let seat = harness.client.seat.clone().unwrap();
    harness.client.recorded.handles[0].activate(&seat);
    harness.roundtrip();
    assert_eq!(harness.active(), RIGHT_SCREEN);
}

#[test]
fn the_shell_knows_the_active_output_before_a_shortcut() {
    let mut harness = two_screens(ClientState::shell());
    harness.motion((2000, 500));
    // The active output is the latest one told when the shortcut arrives, as
    // both come in order on one connection
    harness.shortcut(KEY_META, KEY_L);
    let recorded = &harness.client.recorded;
    assert_eq!(recorded.active_outputs.last().unwrap(), RIGHT_SCREEN);
    assert!(!recorded.shortcuts.is_empty());
}

#[test]
fn windows_and_the_pointer_leave_a_screen_that_is_unplugged() {
    let mut harness = two_screens(ClientState::default());
    let right = harness.client.output(RIGHT_SCREEN);
    let (_panel, _layer) = harness.client.panel_on(Some(&right), 48);
    harness.motion((2000, 500));
    let (_a, floating) = harness.open(true);
    let (surface, maximized) = harness.open(true);
    surface.toplevel.set_maximized();
    harness.draw(1, &surface, (400, 300));
    let (_b, minimized) = harness.open(true);
    harness.aurora.minimize_window(&minimized);

    harness.unplug(RIGHT_SCREEN);
    harness.draw(1, &surface, (400, 300));
    let left = Rectangle::new((0, 0).into(), (1280, 720).into());
    assert!(left.contains(harness.geometry(&floating).loc));
    assert_eq!(harness.geometry(&maximized), left);
    harness.aurora.activate_window(&minimized);
    assert!(left.contains(harness.geometry(&minimized).loc));
    assert!(left.to_f64().contains(harness.pointer_location()));
    assert_eq!(harness.active(), LEFT_SCREEN);
    assert_eq!(harness.client.recorded.closed_layers, 1);
}

#[test]
fn windows_move_along_with_their_screen() {
    let mut harness = Harness::with_screens(ClientState::default(), &[("HDMI-A-1", (1920, 1080))]);
    let (_surface, window) = harness.open(true);
    let before = harness.geometry(&window).loc;
    let pointer = harness.pointer_location();
    // The lid opens, and the panel comes first
    harness.plug(0, LEFT_SCREEN, (1280, 720));
    assert_eq!(
        harness.geometry(&window).loc,
        before + Point::from((1280, 0))
    );
    assert_eq!(
        harness.pointer_location(),
        pointer + Point::from((1280.0, 0.0))
    );
    assert_eq!(harness.active(), "HDMI-A-1");
}

#[test]
fn everything_can_be_unplugged_and_plugged_in_again() {
    let mut harness = two_screens(ClientState::default());
    let (_surface, window) = harness.open(true);
    harness.unplug(LEFT_SCREEN);
    harness.unplug(RIGHT_SCREEN);
    assert!(harness.aurora.active_output().is_none());
    harness.relative_motion((10.0, 10.0));
    harness.plug(0, "HDMI-A-1", (800, 600));
    assert_eq!(harness.active(), "HDMI-A-1");
    let screen = Rectangle::new((0, 0).into(), (800, 600).into());
    assert!(screen.contains(harness.geometry(&window).loc));
}

#[test]
fn a_touchscreen_turns_with_its_screen() {
    let mut harness = two_screens(ClientState::default());
    let panel = harness.output(LEFT_SCREEN);
    panel.change_current_state(None, Some(ServerTransform::_90), None, None);
    harness.aurora.layout_screens();
    let size = harness.aurora.output_geometry(&panel).unwrap().size;
    assert_eq!(size, (720, 1280).into());

    let (surface, window) = harness.open(false);
    harness.aurora.move_window(&window, (0, 0).into());
    let touch = |x, y| input::Touch { x, y, time: 1 };
    let down = |harness: &mut Harness, x, y| {
        let event = InputEvent::<Backend>::TouchDown { event: touch(x, y) };
        harness
            .aurora
            .process_input(event, Some(Positions::Panel(&panel)));
        harness.roundtrip();
        let last = harness.client.recorded.input.last().copied();
        last.filter(|(_, event)| *event == "down").map(|(id, _)| id)
    };
    // The bottom left corner of the panel is the top left of what it shows
    let id = surface.surface.id().protocol_id();
    assert_eq!(down(&mut harness, 10.0, 710.0), Some(id));
}

#[test]
fn surfaces_are_told_the_scale_to_draw_at() {
    let mut harness = two_screens(ClientState::default());
    let set_scale = |harness: &mut Harness, name, scale| {
        let output = harness.output(name);
        output.change_current_state(None, None, Some(output_scale(scale)), None);
        harness.aurora.layout_screens();
        harness.refresh();
    };
    set_scale(&mut harness, RIGHT_SCREEN, 1.5);
    let right = harness.client.output(RIGHT_SCREEN);
    let (panel, _layer) = harness.client.panel_on(Some(&right), 48);
    harness.motion((2000, 100));
    let surface = harness.client.toplevel(true);
    harness.roundtrip();
    let scale = |harness: &Harness, surface: &wayland_client::protocol::wl_surface::WlSurface| {
        let id = surface.id().protocol_id();
        harness.client.recorded.scales.get(&id).copied()
    };
    // Before they draw
    assert_eq!(scale(&harness, &panel), Some(2));
    assert_eq!(scale(&harness, &surface.surface), Some(2));
    harness.draw(0, &surface, (400, 300));
    harness.draw(0, &surface, (400, 300));

    set_scale(&mut harness, RIGHT_SCREEN, 1.0);
    assert_eq!(scale(&harness, &panel), Some(1));
    assert_eq!(scale(&harness, &surface.surface), Some(1));
}

/// Lock with a surface on each screen, without showing a frame.
fn lock_both(harness: &mut Harness) -> [u32; 2] {
    let lock = harness.client.lock();
    [LEFT_SCREEN, RIGHT_SCREEN].map(|name| {
        let output = harness.client.output(name);
        let (surface, _) = harness.client.lock_surface_on(&lock, &output);
        harness.roundtrip();
        let (width, height) = harness.client.recorded.lock_size;
        let buffer = harness.client.buffer(width as i32, height as i32);
        surface.attach(Some(&buffer), 0, 0);
        surface.commit();
        harness.roundtrip();
        surface.id().protocol_id()
    })
}

#[test]
fn the_lock_waits_for_every_screen() {
    let mut harness = two_screens(ClientState::shell());
    lock_both(&mut harness);
    assert_eq!(harness.client.recorded.lock_size, (1920, 1080));
    let (left, right) = (harness.output(LEFT_SCREEN), harness.output(RIGHT_SCREEN));
    harness.aurora.confirm_lock_on(&left);
    harness.aurora.confirm_lock_on(&left);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.locked, 0);
    harness.aurora.confirm_lock_on(&right);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.locked, 1);
}

#[test]
fn the_lock_does_not_wait_for_a_screen_that_is_gone() {
    let mut harness = two_screens(ClientState::shell());
    lock_both(&mut harness);
    let left = harness.output(LEFT_SCREEN);
    harness.aurora.confirm_lock_on(&left);
    harness.unplug(RIGHT_SCREEN);
    assert_eq!(harness.client.recorded.locked, 1);
}

#[test]
fn the_keyboard_is_on_the_lock_screen_the_user_is_at() {
    let mut harness = two_screens(ClientState::shell());
    harness.motion((2000, 500));
    let [left, right] = lock_both(&mut harness);
    assert_eq!(harness.focus(), Some(right));
    harness.click((100, 100));
    assert_eq!(harness.focus(), Some(left));
    harness.key(KEY_ENTER, KeyState::Pressed);
    harness.key(KEY_ENTER, KeyState::Released);
    harness.unplug(LEFT_SCREEN);
    assert_eq!(harness.focus(), Some(right));
    // Still locked, with nothing else to type into
    assert!(harness.aurora.is_locked());
}

/// A backend that can do anything, or nothing.
struct Fake {
    works: bool,
}

impl ScreenBackend for Fake {
    fn test_screens(&self, _: &Aurora, _: &[ScreenState]) -> Result<(), String> {
        Ok(())
    }

    fn follow_screens(&mut self, aurora: &mut Aurora) -> Result<(), String> {
        aurora.layout_screens();
        // Only what it is asked for first fails
        if std::mem::replace(&mut self.works, true) {
            Ok(())
        } else {
            Err("it does not work".into())
        }
    }
}

impl Harness {
    /// Do what clients asked of the screens, and tell them about it.
    fn configure(&mut self, works: bool) {
        self.roundtrip();
        self.aurora.fulfil_screen_requests(&mut Fake { works });
        self.aurora.sync_output_management();
        self.roundtrip();
    }

    /// Ask for another setup, with the first screen as it is.
    fn ask(&mut self, change: impl FnOnce(&client::Client, &ZwlrOutputConfigurationV1)) {
        let manager = self.client.manage_outputs();
        self.client.recorded.heads.clear();
        self.roundtrip();
        let serial = self.client.recorded.heads_serial;
        let configuration = self.client.configuration(&manager, serial);
        change(&self.client, &configuration);
    }
}

#[test]
fn tools_see_the_screens_and_follow_them() {
    let mut harness = two_screens(ClientState::default());
    let _manager = harness.client.manage_outputs();
    harness.roundtrip();
    let recorded = &harness.client.recorded;
    assert_eq!(recorded.heads.len(), 2);
    let head = recorded.head(RIGHT_SCREEN);
    assert_eq!((&*head.make, &*head.serial), ("Liri", "DP-1-serial"));
    assert!(head.enabled);
    assert_eq!((head.position, head.scale), ((1280, 0), 1.0));
    let (mode, size) = &head.modes[0];
    assert_eq!((head.mode.clone(), *size), (Some(mode.id()), (1920, 1080)));

    let serial = recorded.heads_serial;
    harness.unplug(LEFT_SCREEN);
    harness.aurora.sync_output_management();
    harness.roundtrip();
    let recorded = &harness.client.recorded;
    assert_eq!(recorded.heads.len(), 1);
    assert_eq!(recorded.head(RIGHT_SCREEN).position, (0, 0));
    assert_ne!(recorded.heads_serial, serial);

    // Nothing is sent when nothing changed
    let serial = recorded.heads_serial;
    harness.aurora.sync_output_management();
    harness.roundtrip();
    assert_eq!(harness.client.recorded.heads_serial, serial);
}

#[test]
fn tools_can_set_the_screens_up() {
    let mut harness = two_screens(ClientState::default());
    harness.ask(|client, configuration| {
        client.enable_head(configuration, LEFT_SCREEN);
        let head = client.enable_head(configuration, RIGHT_SCREEN);
        head.set_position(0, 720);
        head.set_scale(1.5);
        head.set_transform(Transform::_90);
        head.set_custom_mode(1500, 900, 0);
        configuration.apply();
    });
    harness.configure(true);
    assert_eq!(harness.client.recorded.configured, [Configured::Succeeded]);
    let right = harness.output(RIGHT_SCREEN);
    assert_eq!(
        harness.aurora.output_geometry(&right),
        Some(Rectangle::new((0, 720).into(), (600, 1000).into()))
    );
    let head = harness.client.recorded.head(RIGHT_SCREEN);
    assert_eq!((head.position, head.scale), ((0, 720), 1.5));
    let (_, size) = head
        .modes
        .iter()
        .find(|(mode, _)| Some(mode.id()) == head.mode)
        .unwrap();
    assert_eq!(*size, (1500, 900));
}

#[test]
fn testing_a_setup_changes_nothing() {
    let mut harness = two_screens(ClientState::default());
    harness.ask(|client, configuration| {
        client.enable_head(configuration, LEFT_SCREEN);
        configuration.disable_head(&client.recorded.head(RIGHT_SCREEN).resource);
        configuration.test();
    });
    harness.configure(true);
    assert_eq!(harness.client.recorded.configured, [Configured::Succeeded]);
    assert_eq!(harness.aurora.space.outputs().count(), 2);
}

#[test]
fn a_screen_can_be_turned_off_and_on() {
    let mut harness = two_screens(ClientState::default());
    harness.motion((2000, 500));
    let (_surface, window) = harness.open(true);
    harness.ask(|client, configuration| {
        client.enable_head(configuration, LEFT_SCREEN);
        configuration.disable_head(&client.recorded.head(RIGHT_SCREEN).resource);
        configuration.apply();
    });
    harness.configure(true);
    assert!(!harness.client.recorded.head(RIGHT_SCREEN).enabled);
    assert_eq!(harness.window_output(&window), LEFT_SCREEN);
    assert_eq!(harness.active(), LEFT_SCREEN);

    harness.ask(|client, configuration| {
        client.enable_head(configuration, LEFT_SCREEN);
        client.enable_head(configuration, RIGHT_SCREEN);
        configuration.apply();
    });
    harness.configure(true);
    let head = harness.client.recorded.head(RIGHT_SCREEN);
    assert!(head.enabled && head.mode.is_some());
    assert_eq!(head.position, (1280, 0));
    // Clients see it come back as a new output
    let known = harness.client.recorded.outputs.len();
    harness.client.bind_outputs();
    assert_eq!(harness.client.recorded.outputs.len(), known + 1);
}

#[test]
fn a_setup_that_fails_is_undone() {
    let mut harness = two_screens(ClientState::default());
    harness.ask(|client, configuration| {
        client
            .enable_head(configuration, LEFT_SCREEN)
            .set_scale(2.0);
        client.enable_head(configuration, RIGHT_SCREEN);
        configuration.apply();
    });
    harness.configure(false);
    assert_eq!(harness.client.recorded.configured, [Configured::Failed]);
    let left = harness.output(LEFT_SCREEN);
    let size = harness.aurora.output_geometry(&left).unwrap().size;
    assert_eq!(size, (1280, 720).into());
}

#[test]
fn unusable_setups_are_refused() {
    let mut harness = two_screens(ClientState::default());
    // Nothing would be left to turn a screen on with
    harness.ask(|client, configuration| {
        for name in [LEFT_SCREEN, RIGHT_SCREEN] {
            configuration.disable_head(&client.recorded.head(name).resource);
        }
        configuration.apply();
    });
    harness.configure(true);
    harness.ask(|client, configuration| {
        client
            .enable_head(configuration, LEFT_SCREEN)
            .set_scale(50.0);
        client.enable_head(configuration, RIGHT_SCREEN);
        configuration.apply();
    });
    harness.configure(true);
    let configured = &harness.client.recorded.configured;
    assert_eq!(*configured, [Configured::Failed, Configured::Failed]);
    assert_eq!(harness.aurora.space.outputs().count(), 2);
}

#[test]
fn a_setup_made_for_other_screens_is_cancelled() {
    let mut harness = two_screens(ClientState::default());
    let manager = harness.client.manage_outputs();
    harness.roundtrip();
    let serial = harness.client.recorded.heads_serial;
    let configuration = harness.client.configuration(&manager, serial);
    harness.client.enable_head(&configuration, LEFT_SCREEN);
    harness.client.enable_head(&configuration, RIGHT_SCREEN);
    harness.unplug(RIGHT_SCREEN);
    configuration.apply();
    harness.configure(true);
    assert_eq!(harness.client.recorded.configured, [Configured::Cancelled]);
}

/// Put the second screen below the first, at twice the scale.
fn stack(harness: &mut Harness) {
    harness.ask(|client, configuration| {
        client
            .enable_head(configuration, LEFT_SCREEN)
            .set_position(0, 0);
        let head = client.enable_head(configuration, RIGHT_SCREEN);
        head.set_position(0, 720);
        head.set_scale(2.0);
        configuration.apply();
    });
    harness.configure(true);
}

/// Turn the first screen off.
fn turn_left_off(harness: &mut Harness) {
    harness.ask(|client, configuration| {
        configuration.disable_head(&client.recorded.head(LEFT_SCREEN).resource);
        client.enable_head(configuration, RIGHT_SCREEN);
        configuration.apply();
    });
    harness.configure(true);
}

#[test]
fn a_screen_that_is_plugged_in_again_is_set_up_as_it_was() {
    let mut harness = two_screens(ClientState::default());
    stack(&mut harness);
    harness.unplug(RIGHT_SCREEN);
    harness.plug(1, RIGHT_SCREEN, (1920, 1080));
    let right = harness.output(RIGHT_SCREEN);
    assert_eq!(
        harness.aurora.output_geometry(&right),
        Some(Rectangle::new((0, 720).into(), (960, 540).into()))
    );
}

#[test]
fn each_set_of_screens_has_its_own_setup() {
    let mut harness = two_screens(ClientState::default());
    harness.unplug(RIGHT_SCREEN);
    harness.ask(|client, configuration| {
        client
            .enable_head(configuration, LEFT_SCREEN)
            .set_scale(2.0);
        configuration.apply();
    });
    harness.configure(true);
    harness.plug(1, RIGHT_SCREEN, (1920, 1080));
    // Together for the first time, so the one that stayed is as it was
    let states = harness.aurora.screens.states();
    assert_eq!((states[0].scale, states[1].scale), (2.0, 1.0));

    turn_left_off(&mut harness);
    harness.unplug(RIGHT_SCREEN);
    let states = harness.aurora.screens.states();
    assert_eq!((states[0].enabled, states[0].scale), (true, 2.0));
    harness.plug(1, RIGHT_SCREEN, (1920, 1080));
    let on = harness.aurora.screens.states();
    let on: Vec<_> = on.iter().map(|state| state.enabled).collect();
    assert_eq!(on, [false, true]);
}

#[test]
fn only_a_setup_that_was_applied_is_remembered() {
    let mut harness = two_screens(ClientState::default());
    for (apply, works) in [(false, true), (true, false)] {
        harness.ask(|client, configuration| {
            client.enable_head(configuration, LEFT_SCREEN);
            client
                .enable_head(configuration, RIGHT_SCREEN)
                .set_scale(2.0);
            if apply {
                configuration.apply();
            } else {
                configuration.test();
            }
        });
        harness.configure(works);
    }
    assert_eq!(
        harness.client.recorded.configured,
        [Configured::Succeeded, Configured::Failed]
    );
    assert_eq!(
        harness.aurora.setups.recall(&harness.aurora.screens, &[]),
        []
    );
}

#[test]
fn a_setup_outlives_the_compositor() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("fluo/screens.yaml");
    let mut harness = two_screens(ClientState::default());
    harness.aurora.setups = Setups::load(file.clone());
    stack(&mut harness);
    let wanted = harness.aurora.screens.states();
    drop(harness);

    let mut harness = two_screens(ClientState::default());
    assert_ne!(harness.aurora.screens.states(), wanted);
    harness.aurora.setups = Setups::load(file);
    harness
        .aurora
        .recall_setup(&[LEFT_SCREEN.into(), RIGHT_SCREEN.into()]);
    assert_eq!(harness.aurora.screens.states(), wanted);
}
