// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Idling: notifications, inhibitors and the stages of the backend.

use std::time::Duration;

use fluo_logind::What;

use super::*;
use crate::idle::Stage;

/// A moment after everything the harness waits for is due
fn later(seconds: u64) -> Instant {
    Instant::now() + Duration::from_secs(seconds)
}

/// Lets time pass, and returns what the client was told meanwhile
fn told(harness: &mut Harness, now: Instant) -> Vec<(usize, bool)> {
    harness.aurora.update_idle_inhibition(now);
    harness.aurora.idle_tick(now);
    harness.roundtrip();
    std::mem::take(&mut harness.client.recorded.idle)
}

#[test]
fn idle_notifications_follow_the_input() {
    let mut harness = Harness::new();
    let notification = harness.client.idle_notification(0, 5_000, false);
    harness.roundtrip();

    assert!(told(&mut harness, later(4)).is_empty());
    assert_eq!(told(&mut harness, later(5)), [(0, true)]);
    harness.motion((10, 10));
    harness.roundtrip();
    assert_eq!(
        std::mem::take(&mut harness.client.recorded.idle),
        [(0, false)]
    );
    assert_eq!(told(&mut harness, later(5)), [(0, true)]);

    notification.destroy();
    harness.roundtrip();
    assert_eq!(harness.aurora.idle.tracker.next_deadline(), None);
}

#[test]
fn a_window_on_screen_can_inhibit_idling() {
    let mut harness = Harness::new();
    let (surface, window) = harness.open(false);
    let _idle = harness.client.idle_notification(0, 5_000, false);
    let _input = harness.client.idle_notification(1, 5_000, true);
    let inhibitor = harness.client.inhibit_idle(&surface.surface);
    harness.roundtrip();

    // Only what asks about input alone hears of it
    assert_eq!(told(&mut harness, later(10)), [(1, true)]);

    // A window that cannot be seen holds nothing back
    harness.aurora.minimize_window(&window);
    assert!(told(&mut harness, later(1)).is_empty());
    assert_eq!(told(&mut harness, later(10)), [(0, true)]);

    // Showing it again wakes what was idle
    harness.aurora.show_window(&window);
    assert_eq!(told(&mut harness, later(10)), [(0, false)]);

    inhibitor.destroy();
    harness.roundtrip();
    assert!(told(&mut harness, later(1)).is_empty());
    assert_eq!(told(&mut harness, later(10)), [(0, true)]);
}

#[test]
fn the_stages_are_asked_of_the_backend_and_logind_locks_hold_them_back() {
    let mut harness = Harness::new();
    let stages = [
        (Stage::Blank, Duration::from_secs(5)),
        (Stage::Lock, Duration::from_secs(10)),
    ];
    harness.aurora.set_idle_stages(&stages, Instant::now());
    let asked = |harness: &mut Harness| std::mem::take(&mut harness.aurora.backend_requests);
    let stage = |stage, idle| BackendRequest::Idle { stage, idle };

    harness.aurora.idle.blocked = What::IDLE;
    told(&mut harness, later(60));
    assert!(asked(&mut harness).is_empty());

    harness.aurora.idle.blocked = What::SLEEP;
    told(&mut harness, later(0));
    told(&mut harness, later(60));
    assert_eq!(
        asked(&mut harness),
        [stage(Stage::Blank, true), stage(Stage::Lock, true)]
    );

    // A lock taken now leaves the screen off
    harness.aurora.idle.blocked = What::IDLE;
    told(&mut harness, later(60));
    assert!(asked(&mut harness).is_empty());

    harness.key(KEY_A, KeyState::Pressed);
    assert_eq!(
        asked(&mut harness),
        [stage(Stage::Blank, false), stage(Stage::Lock, false)]
    );
    harness.key(KEY_A, KeyState::Released);

    // Closing the lid is not the user coming back, opening it is
    harness.aurora.idle.blocked = What::empty();
    told(&mut harness, later(0));
    told(&mut harness, later(60));
    asked(&mut harness);
    harness.switch(Switch::Lid, SwitchState::On);
    assert_eq!(asked(&mut harness), [BackendRequest::Lid { closed: true }]);
    harness.switch(Switch::Lid, SwitchState::Off);
    assert_eq!(
        asked(&mut harness),
        [
            stage(Stage::Blank, false),
            stage(Stage::Lock, false),
            BackendRequest::Lid { closed: false }
        ]
    );
}

#[test]
fn an_inhibitor_undims_a_screen_that_has_not_blanked() {
    let mut harness = Harness::new();
    let stages = [
        (Stage::Dim, Duration::from_secs(5)),
        (Stage::Blank, Duration::from_secs(10)),
    ];
    harness.aurora.set_idle_stages(&stages, Instant::now());
    let asked = |harness: &mut Harness| std::mem::take(&mut harness.aurora.backend_requests);
    let stage = |stage, idle| BackendRequest::Idle { stage, idle };

    // A lock held already keeps the screen from dimming
    harness.aurora.idle.blocked = What::IDLE;
    told(&mut harness, later(60));
    assert!(asked(&mut harness).is_empty());

    harness.aurora.idle.blocked = What::empty();
    told(&mut harness, later(0));
    told(&mut harness, later(5));
    assert_eq!(asked(&mut harness), [stage(Stage::Dim, true)]);
    harness.aurora.idle.blocked = What::IDLE;
    told(&mut harness, later(5));
    assert_eq!(asked(&mut harness), [stage(Stage::Dim, false)]);

    // Once blank, it stays as it is until the user is back
    harness.aurora.idle.blocked = What::empty();
    told(&mut harness, later(0));
    told(&mut harness, later(10));
    assert_eq!(
        asked(&mut harness),
        [stage(Stage::Dim, true), stage(Stage::Blank, true)]
    );
    harness.aurora.idle.blocked = What::IDLE;
    told(&mut harness, later(10));
    assert!(asked(&mut harness).is_empty());

    harness.key(KEY_A, KeyState::Pressed);
    assert_eq!(
        asked(&mut harness),
        [stage(Stage::Dim, false), stage(Stage::Blank, false)]
    );
}
