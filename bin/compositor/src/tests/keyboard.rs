// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard settings, as clients see them.

use settei::value::Value;

use super::*;
use crate::peripherals::Keyboard;

fn layouts(names: &[&str]) -> (&'static str, Value) {
    let names = names.iter().map(|&name| name.to_owned()).collect();
    ("layouts", Value::StringArray(names))
}

fn configure(harness: &mut Harness, choices: &[(&str, Value)]) {
    harness
        .aurora
        .configure_keyboard(&Keyboard::installed(choices));
    harness.roundtrip();
}

#[test]
fn clients_hear_of_the_repeat_settings() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(false);

    configure(&mut harness, &[]);
    assert_eq!(harness.client.recorded.repeat_info, Some((25, 400)));
    configure(&mut harness, &[("repeat", Value::Bool(false))]);
    assert_eq!(harness.client.recorded.repeat_info, Some((0, 400)));
}

#[test]
fn another_layout_gives_another_keymap() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(false);
    let keymaps = harness.client.recorded.keymaps.len();

    // The defaults are the keymap it started with
    configure(&mut harness, &[]);
    assert_eq!(harness.client.recorded.keymaps.len(), keymaps);

    configure(&mut harness, &[layouts(&["it", "de"])]);
    assert_eq!(harness.client.recorded.keymaps.len(), keymaps + 1);
    let keymap = harness.client.recorded.keymaps.last().unwrap();
    assert!(keymap.contains("Italian"), "{keymap}");
    assert!(keymap.contains("German"), "{keymap}");

    // Only the repeats differ, so the keymap stays
    configure(
        &mut harness,
        &[layouts(&["it", "de"]), ("repeat", Value::Bool(false))],
    );
    assert_eq!(harness.client.recorded.keymaps.len(), keymaps + 1);
}

#[test]
fn an_unknown_layout_keeps_the_keymap() {
    let mut harness = Harness::new();
    let (_surface, _window) = harness.open(false);
    configure(&mut harness, &[layouts(&["it"])]);
    let keymaps = harness.client.recorded.keymaps.len();

    configure(&mut harness, &[layouts(&["no-such-layout"])]);
    assert_eq!(harness.client.recorded.keymaps.len(), keymaps);
}
