// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The desktop's shortcuts, from the key to who acts on it.

use super::*;

/// Press `key` while holding the modifiers, and release them all
fn chord(harness: &mut Harness, modifiers: &[u32], key: u32) {
    for &modifier in modifiers {
        harness.key(modifier, KeyState::Pressed);
    }
    harness.key(key, KeyState::Pressed);
    harness.key(key, KeyState::Released);
    for &modifier in modifiers.iter().rev() {
        harness.key(modifier, KeyState::Released);
    }
    harness.roundtrip();
}

fn told(harness: &Harness) -> Vec<(&str, bool)> {
    harness
        .client
        .recorded
        .shortcuts
        .iter()
        .map(|(name, pressed)| (name.as_str(), *pressed))
        .collect()
}

#[test]
fn window_shortcuts_maximize_restore_and_tile() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(false);
    let layout = || window.state().layout;

    // Maximizing twice does not restore
    for _ in 0..2 {
        chord(&mut harness, &[KEY_META], KEY_UP);
        assert_eq!(layout(), Layout::Maximized);
    }
    chord(&mut harness, &[KEY_META], KEY_DOWN);
    assert_eq!(layout(), Layout::Floating);
    chord(&mut harness, &[KEY_META], KEY_M);
    assert_eq!(layout(), Layout::Maximized);
    chord(&mut harness, &[KEY_META], KEY_M);
    assert_eq!(layout(), Layout::Floating);
    chord(&mut harness, &[KEY_META], KEY_LEFT);
    assert_eq!(layout(), Layout::TiledLeft);
    for key in [KEY_UP, KEY_LEFT, KEY_M] {
        assert!(!harness.client.recorded.keys.contains(&key));
    }
}

#[test]
fn modifiers_have_to_match_exactly() {
    let mut harness = Harness::new();
    let (_surface, window) = harness.open(false);

    chord(&mut harness, &[KEY_META, KEY_SHIFT], KEY_LEFT);
    assert_eq!(window.state().layout, Layout::Floating);
    assert!(harness.client.recorded.keys.contains(&KEY_LEFT));
}

#[test]
fn the_shell_hears_of_its_shortcuts_and_applications_do_not() {
    let mut harness = Harness::shell();
    let (_surface, _window) = harness.open(false);

    chord(&mut harness, &[KEY_META], KEY_L);
    assert_eq!(
        told(&harness),
        [("lock-screen", true), ("lock-screen", false)]
    );
    assert!(!harness.client.recorded.keys.contains(&KEY_L));
}

#[test]
fn the_launchpad_keys_open_the_main_menu() {
    let mut harness = Harness::shell();
    let (_surface, _window) = harness.open(false);

    for key in [KEY_DASHBOARD, KEY_ALL_APPLICATIONS] {
        harness.client.recorded.shortcuts.clear();
        chord(&mut harness, &[], key);
        assert_eq!(
            told(&harness),
            [("main-menu", true), ("main-menu", false)],
            "{key}"
        );
        assert!(!harness.client.recorded.keys.contains(&key));
    }
    // Nothing shows the windows yet, so Mission Control is not taken
    chord(&mut harness, &[], KEY_SCALE);
    assert!(harness.client.recorded.keys.contains(&KEY_SCALE));
}

#[test]
fn without_a_shell_its_keys_reach_applications() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(false);

    chord(&mut harness, &[KEY_META], KEY_L);
    assert!(harness.client.recorded.keys.contains(&KEY_L));
}

#[test]
fn a_shortcut_bound_by_the_user_replaces_the_default() {
    let mut harness = Harness::shell();
    let (_surface, window) = harness.open(false);
    harness.aurora.bindings = Bindings::installed(&[("lock-screen", "Super+q")]);

    chord(&mut harness, &[KEY_META], KEY_Q);
    assert_eq!(
        told(&harness),
        [("lock-screen", true), ("lock-screen", false)]
    );
    // Its old keys are free, and close still has its other ones
    chord(&mut harness, &[KEY_META], KEY_L);
    assert!(harness.client.recorded.keys.contains(&KEY_L));
    assert!(window.state().mapped);
}

#[test]
fn a_window_switch_lasts_while_its_own_modifier_is_held() {
    let mut harness = Harness::new();
    let (_first, _) = harness.open(false);
    let (_second, _) = harness.open(false);
    harness.aurora.bindings = Bindings::installed(&[("switch-windows", "Ctrl+j")]);

    harness.key(KEY_CTRL, KeyState::Pressed);
    harness.key(KEY_J, KeyState::Pressed);
    harness.key(KEY_J, KeyState::Released);
    assert!(harness.aurora.switcher.is_some());
    harness.key(KEY_CTRL, KeyState::Released);
    assert!(harness.aurora.switcher.is_none());
}

#[test]
fn a_window_switch_without_a_modifier_ends_at_once() {
    let mut harness = Harness::new();
    let (_first, first) = harness.open(false);
    let (_second, _) = harness.open(false);
    harness.aurora.bindings = Bindings::installed(&[("switch-windows", "j")]);

    harness.key(KEY_J, KeyState::Pressed);
    assert!(harness.aurora.switcher.is_none());
    assert!(harness.aurora.windows.last() == Some(&first));
}

#[test]
fn ctrl_alt_backspace_ends_the_compositor() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(false);

    chord(&mut harness, &[], KEY_BACKSPACE);
    chord(&mut harness, &[KEY_CTRL], KEY_BACKSPACE);
    assert!(!harness.aurora.quit);
    harness.client.recorded.keys.clear();
    chord(&mut harness, &[KEY_CTRL, KEY_ALT], KEY_BACKSPACE);
    assert!(harness.aurora.quit);
    assert!(!harness.client.recorded.keys.contains(&KEY_BACKSPACE));
}

#[test]
fn an_application_can_inhibit_the_shortcuts_until_they_are_restored() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(false);
    // Without an inhibitor the restoring keys are the application's
    chord(&mut harness, &[KEY_META], KEY_ESC);
    assert!(harness.client.recorded.keys.contains(&KEY_ESC));
    harness.client.recorded.keys.clear();

    let _inhibitor = harness.client.inhibit_shortcuts(&surface.surface);
    harness.roundtrip();
    assert_eq!(harness.client.recorded.inhibiting, [true]);
    chord(&mut harness, &[KEY_META], KEY_UP);
    assert_eq!(window.state().layout, Layout::Floating);
    assert!(harness.client.recorded.keys.contains(&KEY_UP));

    chord(&mut harness, &[KEY_META], KEY_ESC);
    assert_eq!(harness.client.recorded.inhibiting, [true, false]);
    assert!(!harness.client.recorded.keys.contains(&KEY_ESC));
    chord(&mut harness, &[KEY_META], KEY_UP);
    assert_eq!(window.state().layout, Layout::Maximized);

    chord(&mut harness, &[KEY_META], KEY_ESC);
    assert_eq!(harness.client.recorded.inhibiting, [true, false, true]);
    chord(&mut harness, &[KEY_META], KEY_DOWN);
    assert_eq!(window.state().layout, Layout::Maximized);
}
