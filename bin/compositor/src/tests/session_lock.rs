// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Locking the session.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface as ServerSurface;
use wayland_client::{Proxy, protocol::wl_surface::WlSurface};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_surface_v1::ExtSessionLockSurfaceV1, ext_session_lock_v1::ExtSessionLockV1,
};

use super::*;
use crate::input::Target;

/// Lock, and show a lock surface covering the output.
fn lock(harness: &mut Harness) -> (ExtSessionLockV1, WlSurface, ExtSessionLockSurfaceV1) {
    let lock = harness.client.lock();
    let (surface, role) = harness.client.lock_surface(&lock);
    harness.roundtrip();
    let (width, height) = harness.client.recorded.lock_size;
    let buffer = harness.client.buffer(width as i32, height as i32);
    surface.attach(Some(&buffer), 0, 0);
    surface.commit();
    // What the backend does after showing a frame
    harness.aurora.confirm_lock();
    harness.roundtrip();
    (lock, surface, role)
}

fn focus(harness: &Harness) -> Option<ServerSurface> {
    harness.aurora.seat.get_keyboard().unwrap().current_focus()
}

#[test]
fn only_the_shell_can_lock() {
    assert!(!Harness::new().client.can_lock());
    assert!(Harness::shell().client.can_lock());
}

#[test]
fn the_lock_is_confirmed_only_after_a_frame() {
    let mut harness = Harness::shell();
    let _lock = harness.client.lock();
    harness.roundtrip();
    assert!(harness.aurora.is_locked());
    assert_eq!(harness.client.recorded.locked, 0);

    harness.aurora.confirm_lock();
    harness.roundtrip();
    assert_eq!(harness.client.recorded.locked, 1);
}

#[test]
fn console_and_brightness_keys_work_on_the_lock_screen() {
    let mut harness = Harness::shell();
    let (_lock, _surface, _role) = lock(&mut harness);
    assert!(harness.aurora.is_locked());

    console_key(&mut harness, KEY_F1);
    harness.key(KEY_BRIGHTNESSUP, KeyState::Pressed);
    harness.key(KEY_BRIGHTNESSUP, KeyState::Released);
    harness.roundtrip();
    assert_eq!(
        harness.aurora.backend_requests,
        [
            BackendRequest::SwitchVt(1),
            BackendRequest::Brightness(Step::Up),
        ]
    );
    // The lock screen never saw them
    assert!(!harness.client.recorded.keys.contains(&KEY_F1));
    assert!(!harness.client.recorded.keys.contains(&KEY_BRIGHTNESSUP));
}

#[test]
fn power_keys_work_on_the_lock_screen() {
    let mut harness = Harness::shell();
    let (_lock, _surface, _role) = lock(&mut harness);
    assert!(harness.aurora.is_locked());

    for key in [KEY_POWER, KEY_SLEEP, KEY_SUSPEND] {
        harness.key(key, KeyState::Pressed);
        harness.key(key, KeyState::Released);
    }
    harness.roundtrip();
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
    // The lock screen never saw them
    for key in [KEY_POWER, KEY_SLEEP, KEY_SUSPEND] {
        assert!(!harness.client.recorded.keys.contains(&key), "{key}");
    }
}

#[test]
fn a_locked_session_takes_no_input() {
    let mut harness = Harness::shell();
    let (_first_surface, first) = harness.open(true);
    let (_second_surface, second) = harness.open(true);

    let (lock_object, _surface, _role) = lock(&mut harness);

    assert_eq!(harness.client.recorded.lock_size, (1280, 720));
    let lock_surface = harness.aurora.lock_surface(&harness.first());
    assert!(lock_surface.is_some());
    assert_eq!(focus(&harness), lock_surface);
    assert!(!first.is_activated() && !second.is_activated());

    // Neither clicking where a window is nor shortcuts reach the session
    let location = harness.geometry(&first).loc + Point::from((5, 5));
    let target = harness.aurora.target_at(location.to_f64());
    assert!(matches!(target, Some(Target::Lock(..))));
    harness.click(location);
    harness.shortcut(KEY_ALT, KEY_TAB);
    assert_eq!(focus(&harness), lock_surface);
    assert!(harness.client.recorded.keys.contains(&KEY_TAB));

    // A window asking for attention doesn't get it
    harness.aurora.activate_window(&first);
    let (_third_surface, third) = harness.open(true);
    assert_eq!(focus(&harness), lock_surface);
    assert!(!third.is_activated());

    lock_object.unlock_and_destroy();
    harness.roundtrip();
    assert!(!harness.aurora.is_locked());
    assert_eq!(focus(&harness), third.surface());
}

/// The protocol requires that normal clients get no input once locked. The lock
/// surface is the only other one to get it.
#[test]
fn normal_clients_get_no_input_while_locked() {
    let down = |event| InputEvent::TouchDown { event };
    let slide = |event| InputEvent::TouchMotion { event };
    let up = |event| InputEvent::TouchUp { event };

    let mut harness = Harness::shell();
    let (window_surface, window) = harness.open(false);
    let inside = harness.geometry(&window).loc + Point::from((50, 50));
    let beside = inside + Point::from((20, 20));

    // A button, a finger and a key are held on the window while locking
    harness.motion(inside);
    harness.button(ButtonState::Pressed);
    harness.touch(down, inside);
    harness.key(KEY_A, KeyState::Pressed);
    harness.roundtrip();
    let app = window_surface.surface.id().protocol_id();
    assert!(harness.client.recorded.input.contains(&(app, "down")));
    harness.client.recorded.input.clear();

    let (_lock, lock_surface, _role) = lock(&mut harness);
    let locked = lock_surface.id().protocol_id();

    harness.motion(beside);
    harness.button(ButtonState::Released);
    harness.touch(slide, beside);
    harness.touch(up, beside);
    harness.key(KEY_A, KeyState::Released);

    harness.motion(inside);
    harness.button(ButtonState::Pressed);
    harness.button(ButtonState::Released);
    harness.touch(down, inside);
    harness.touch(slide, beside);
    harness.touch(up, beside);
    harness.key(KEY_TAB, KeyState::Pressed);
    harness.key(KEY_TAB, KeyState::Released);
    harness.roundtrip();

    let input = &harness.client.recorded.input;
    assert!(
        input.iter().all(|(surface, _)| *surface == locked),
        "{input:?}, lock surface {locked}"
    );
    for event in [
        "key",
        "enter",
        "motion",
        "button",
        "down",
        "touch motion",
        "up",
    ] {
        assert!(input.contains(&(locked, event)), "no {event}: {input:?}");
    }
}

#[test]
fn locking_dismisses_popups() {
    let mut harness = Harness::shell();
    let (surface, window) = harness.open(false);
    harness.click(harness.geometry(&window).loc + Point::from((50, 50)));
    let serial = harness.client.recorded.button_serial.unwrap();
    let _menu = harness.client.menu(&surface.xdg, serial);
    harness.roundtrip();

    lock(&mut harness);

    assert_eq!(harness.client.recorded.dismissed_popups, 1);
    let keyboard = harness.aurora.seat.get_keyboard().unwrap();
    assert!(!keyboard.is_grabbed());
    assert_eq!(
        focus(&harness),
        harness.aurora.lock_surface(&harness.first())
    );
}

#[test]
fn a_second_lock_is_refused() {
    let mut harness = Harness::shell();
    lock(&mut harness);
    let first = harness.aurora.lock_surface(&harness.first());

    let _second = harness.client.lock();
    harness.roundtrip();

    assert_eq!(harness.client.recorded.refused_locks, 1);
    assert!(harness.aurora.is_locked());
    assert_eq!(harness.aurora.lock_surface(&harness.first()), first);
}

#[test]
fn the_session_stays_locked_until_a_new_shell_unlocks_it() {
    let mut harness = Harness::shell();
    let _lock = lock(&mut harness);

    // The shell goes away
    harness.connect(ClientState::shell());
    assert!(harness.aurora.is_locked());
    assert!(harness.aurora.lock_surface(&harness.first()).is_none());

    // Its replacement takes the lock over
    let (new_lock, _surface, _role) = lock(&mut harness);
    assert_eq!(harness.client.recorded.locked, 1);
    assert_eq!(
        focus(&harness),
        harness.aurora.lock_surface(&harness.first())
    );

    new_lock.unlock_and_destroy();
    harness.roundtrip();
    assert!(!harness.aurora.is_locked());
}

#[test]
fn unlocking_the_way_qt_does_keeps_the_client_connected() {
    let mut harness = Harness::shell();
    let (lock, surface, role) = lock(&mut harness);

    lock.unlock_and_destroy();
    role.destroy();
    surface.attach(None, 0, 0);
    surface.commit();
    surface.destroy();
    harness.client.connection.flush().unwrap();
    harness.serve();
    // A roundtrip would wait forever on a broken connection, so look for an error first
    if let Some(guard) = harness.client.queue.as_ref().unwrap().prepare_read() {
        let _ = guard.read();
    }
    assert!(harness.client.connection.protocol_error().is_none());
    assert!(!harness.aurora.is_locked());
}

#[test]
fn shortcuts_are_the_lock_screens_keys_while_locked() {
    let mut harness = Harness::shell();
    let (_lock, _surface, _role) = lock(&mut harness);

    harness.shortcut(KEY_META, KEY_L);
    assert!(harness.client.recorded.shortcuts.is_empty());
    assert!(harness.client.recorded.keys.contains(&KEY_L));
}

#[test]
fn the_release_of_a_shortcut_follows_its_press_onto_the_lock_screen() {
    let mut harness = Harness::shell();
    harness.key(KEY_META, KeyState::Pressed);
    harness.key(KEY_L, KeyState::Pressed);
    let (_lock, _surface, _role) = lock(&mut harness);
    harness.key(KEY_L, KeyState::Released);
    harness.roundtrip();

    let lock_screen = |pressed| ("lock-screen".to_owned(), pressed);
    assert_eq!(
        harness.client.recorded.shortcuts,
        [lock_screen(true), lock_screen(false)]
    );
    assert!(!harness.client.recorded.keys.contains(&KEY_L));
}

#[test]
fn ctrl_alt_backspace_works_on_the_lock_screen() {
    let mut harness = Harness::shell();
    let (_lock, _surface, _role) = lock(&mut harness);

    console_key(&mut harness, KEY_BACKSPACE);
    assert!(harness.aurora.quit);
}

#[test]
fn only_the_shell_can_bind_the_link() {
    assert!(Harness::shell().client.has_shell_link());
    assert!(!Harness::new().client.has_shell_link());
}

#[test]
fn the_shell_is_asked_to_show_the_power_menu_until_it_says_so() {
    let mut harness = Harness::shell();
    let serial = harness.aurora.show_power_menu().unwrap();
    harness.roundtrip();
    assert_eq!(harness.client.recorded.power_menus, [serial]);
    assert!(harness.aurora.power_menu_pending(serial));

    harness.client.power_menu_shown(serial);
    harness.roundtrip();
    assert!(!harness.aurora.power_menu_pending(serial));
    // The next one is another
    let next = harness.aurora.show_power_menu().unwrap();
    assert_ne!(next, serial);
    assert!(harness.aurora.power_menu_pending(next));
    // An answer to the one before does not count for it
    harness.client.power_menu_shown(serial);
    harness.roundtrip();
    assert!(harness.aurora.power_menu_pending(next));
}

#[test]
fn the_shell_hears_of_the_brightness_unless_locked() {
    let mut harness = Harness::shell();
    harness.aurora.send_brightness(40);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.brightness, [40]);

    let (_lock, _surface, _role) = lock(&mut harness);
    harness.aurora.send_brightness(45);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.brightness, [40]);
}

#[test]
fn nobody_shows_the_power_menu_on_the_lock_screen_or_without_a_shell() {
    // Applications do not get the link, so nothing is there to ask
    let mut harness = Harness::new();
    assert_eq!(harness.aurora.show_power_menu(), None);

    let mut harness = Harness::shell();
    let (_lock, _surface, _role) = lock(&mut harness);
    assert!(harness.aurora.is_locked());
    assert_eq!(harness.aurora.show_power_menu(), None);
    harness.roundtrip();
    assert!(harness.client.recorded.power_menus.is_empty());
}

#[test]
fn a_shell_that_went_away_is_not_asked() {
    let mut harness = Harness::shell();
    assert!(harness.aurora.show_power_menu().is_some());
    // The shell restarts: its link goes with its connection
    harness.connect(ClientState::default());
    harness.roundtrip();
    assert_eq!(harness.aurora.show_power_menu(), None);
}

#[test]
fn the_latest_shell_is_asked() {
    let mut harness = Harness::shell();
    harness.connect(ClientState::shell());
    let serial = harness.aurora.show_power_menu().unwrap();
    harness.roundtrip();
    assert_eq!(harness.client.recorded.power_menus, [serial]);
}

#[test]
fn the_library_of_the_shell_talks_to_the_compositor() {
    use std::{sync::mpsc, time::Duration};

    use fluo_shell_client::{Event, Link};

    let mut harness = Harness::new();
    let (server, socket) = std::os::unix::net::UnixStream::pair().unwrap();
    harness
        .display
        .handle()
        .insert_client(server, std::sync::Arc::new(ClientState::shell()))
        .unwrap();
    let (events, heard) = mpsc::channel();
    // Connecting waits for the compositor, which must run meanwhile
    let connecting = std::thread::spawn(move || {
        Link::connect(socket, move |event| events.send(event).is_ok()).unwrap()
    });
    while !connecting.is_finished() {
        harness.serve();
        std::thread::yield_now();
    }
    let link = connecting.join().unwrap();

    // The bind may still be on its way
    let start = std::time::Instant::now();
    let serial = loop {
        harness.serve();
        if let Some(serial) = harness.aurora.show_power_menu() {
            break serial;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "no link");
        std::thread::yield_now();
    };
    let next = |harness: &mut Harness| loop {
        harness.serve();
        match heard.recv_timeout(Duration::from_millis(10)) {
            Ok(event) => break event,
            Err(_) => assert!(start.elapsed() < Duration::from_secs(5), "no event"),
        }
    };
    let name = "test".into();
    assert_eq!(next(&mut harness), Event::ActiveOutput { name });
    assert_eq!(next(&mut harness), Event::PowerMenu { serial });
    assert!(harness.aurora.power_menu_pending(serial));

    link.power_menu_shown(serial);
    while harness.aurora.power_menu_pending(serial) {
        harness.serve();
        assert!(start.elapsed() < Duration::from_secs(5), "no answer");
        std::thread::yield_now();
    }
}
