// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service against a compositor of its own.

mod common;

use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use common::{Answer, Compositor, FakeScreen, laptop_and_monitor};
use fluo_screens::{Draft, Event, Mode, Screen, Service, Transform};
use tempfile::TempDir;

const LONG: Duration = Duration::from_secs(60);
const SHORT: Duration = Duration::from_millis(300);

struct Test {
    compositor: Compositor,
    events: Receiver<Event>,
    /// Nothing once it was dropped
    service: Option<Service>,
    draft: Draft,
    _dir: TempDir,
}

impl Test {
    fn new(confirm_time: Duration) -> Test {
        Test::with(laptop_and_monitor(), confirm_time)
    }

    fn with(screens: Vec<FakeScreen>, confirm_time: Duration) -> Test {
        let dir = tempfile::tempdir().unwrap();
        let compositor = Compositor::start(&dir.path().join("wayland"), screens);
        let (sender, events) = mpsc::channel();
        let sink = move |event| sender.send(event).is_ok();
        let service = Service::start_on(compositor.connect(), confirm_time, sink);
        Test {
            compositor,
            events,
            service: Some(service),
            draft: Draft::default(),
            _dir: dir,
        }
    }

    fn next(&mut self) -> Event {
        let event = self.events.recv_timeout(Duration::from_secs(5)).unwrap();
        if let Event::Screens(screens) = &event {
            self.draft.update(screens.clone());
        }
        event
    }

    /// The next event that is not about the screens or the time left
    fn next_other(&mut self) -> Event {
        loop {
            match self.next() {
                Event::Screens(_) | Event::Confirm(Some(_)) => {}
                event => return event,
            }
        }
    }

    fn ready(confirm_time: Duration) -> Test {
        let mut test = Test::new(confirm_time);
        assert_eq!(test.next_other(), Event::Available(true));
        test
    }

    fn service(&self) -> &Service {
        self.service.as_ref().unwrap()
    }

    /// Applies the draft with another scale of the panel
    fn apply_scale(&mut self, scale: f64) {
        self.draft.set_scale("eDP-1", scale);
        self.service().apply(self.draft.setups());
    }

    fn scale(&self) -> f64 {
        self.compositor.screen("eDP-1").scale
    }

    /// Waits for something to happen in the compositor
    #[track_caller]
    fn wait_until(&self, condition: impl Fn(&Compositor) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !condition(&self.compositor) {
            assert!(Instant::now() < end, "{:?}", self.compositor.screens());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn names(screens: &[Screen]) -> Vec<&str> {
    screens.iter().map(|screen| &*screen.name).collect()
}

#[test]
fn it_lists_the_screens_with_the_panel_first() {
    let mut test = Test::new(LONG);
    let Event::Screens(screens) = test.next() else {
        panic!("the screens come first");
    };
    assert_eq!(test.next(), Event::Available(true));
    assert_eq!(names(&screens), ["eDP-1", "DP-1"]);
    let monitor = &screens[1];
    assert_eq!((&*monitor.make, &*monitor.model), ("Liri", "Desk monitor"));
    assert_eq!(monitor.modes.len(), 2);
    let mode = Mode {
        width: 2560,
        height: 1440,
        refresh: 59_951,
    };
    assert_eq!(
        (monitor.preferred, monitor.setup.mode),
        (Some(mode), Some(mode))
    );
    assert_eq!(monitor.setup.position, Some((1920, 0)));
    assert!(monitor.setup.enabled && !monitor.is_built_in());
}

#[test]
fn a_setup_is_applied_and_kept() {
    let mut test = Test::ready(SHORT);
    test.draft.set_resolution("DP-1", (1920, 1080));
    test.draft.set_transform("DP-1", Transform::Turned90);
    test.apply_scale(1.5);
    // The screens as they are then come first, so that nothing is left to apply
    assert!(matches!(test.next(), Event::Screens(_)));
    assert!(!test.draft.is_changed());
    assert_eq!(test.next(), Event::Applied(true));
    assert_eq!(test.next(), Event::Confirm(Some(1)));
    test.service().keep();
    assert_eq!(test.next(), Event::Confirm(None));

    std::thread::sleep(SHORT * 2);
    assert_eq!(test.compositor.asked(), 1);
    assert_eq!(test.scale(), 1.5);
    let monitor = test.compositor.screen("DP-1");
    assert_eq!((monitor.mode, monitor.transform), ((1920, 1080, 60_000), 1));
    assert_eq!(monitor.position, (1280, 0));
}

#[test]
fn a_screen_is_turned_off_and_on() {
    let mut test = Test::ready(LONG);
    for enabled in [false, true] {
        test.draft.set_enabled("DP-1", enabled);
        test.service().apply(test.draft.setups());
        assert_eq!(test.next_other(), Event::Applied(true));
        test.service().keep();
        assert_eq!(test.next_other(), Event::Confirm(None));
        assert_eq!(test.compositor.screen("DP-1").enabled, enabled);
    }
    assert_eq!(test.compositor.screens(), laptop_and_monitor());
}

#[test]
fn a_setup_that_nobody_confirms_is_undone() {
    let mut test = Test::ready(SHORT);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    assert_eq!(test.scale(), 2.0);
    assert_eq!(test.next_other(), Event::Confirm(None));
    assert!(matches!(test.next(), Event::Screens(_)));
    assert_eq!(test.compositor.screens(), laptop_and_monitor());
}

#[test]
fn the_seconds_are_counted_down() {
    let mut test = Test::ready(Duration::from_millis(2100));
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    let mut counted = Vec::new();
    while let Event::Confirm(Some(left)) = test.next() {
        counted.push(left);
    }
    assert_eq!(counted, [3, 2, 1]);
}

#[test]
fn a_setup_is_undone_when_asked() {
    let mut test = Test::ready(LONG);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    test.service().revert();
    assert_eq!(test.next_other(), Event::Confirm(None));
    test.wait_until(|compositor| compositor.screens() == laptop_and_monitor());
}

#[test]
fn a_setup_is_undone_when_the_service_ends() {
    let mut test = Test::ready(LONG);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    test.service = None;
    assert_eq!(test.compositor.screens(), laptop_and_monitor());

    // Also when it did not hear yet that it worked
    let mut test = Test::ready(LONG);
    test.apply_scale(2.0);
    test.service = None;
    assert_eq!(test.compositor.asked(), 2);
    assert_eq!(test.compositor.screens(), laptop_and_monitor());
}

#[test]
fn a_setup_that_was_kept_outlives_the_service() {
    let mut test = Test::ready(LONG);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    test.service().keep();
    test.service = None;
    assert_eq!(test.scale(), 2.0);
}

#[test]
fn a_setup_that_does_not_work_leaves_nothing_to_confirm() {
    let mut test = Test::ready(SHORT);
    test.compositor.answer(&[Answer::Fail, Answer::Cancel]);
    for _ in 0..2 {
        test.apply_scale(2.0);
        assert_eq!(test.next_other(), Event::Applied(false));
    }
    assert_eq!(test.scale(), 1.0);
    assert!(test.events.recv_timeout(SHORT * 2).is_err());
    // It can be tried again
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
}

#[test]
fn a_setup_for_other_screens_is_refused() {
    let mut test = Test::ready(LONG);
    let setups = test.draft.setups();
    test.compositor.unplug("DP-1");
    assert!(matches!(test.next(), Event::Screens(_)));
    test.service().apply(setups);
    assert_eq!(test.next(), Event::Applied(false));
    assert_eq!(test.compositor.asked(), 0);
}

#[test]
fn going_back_is_tried_again_when_the_screens_change_meanwhile() {
    let mut test = Test::ready(LONG);
    let answers = [Answer::Succeed, Answer::Cancel, Answer::Cancel];
    test.compositor.answer(&answers);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    test.service().revert();
    test.wait_until(|compositor| compositor.screens() == laptop_and_monitor());
    assert_eq!(test.compositor.asked(), 4);
}

#[test]
fn going_back_waits_for_a_monitor_that_went_away() {
    let mut test = Test::ready(SHORT);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    let monitor = test.compositor.unplug("DP-1");
    assert_eq!(test.next_other(), Event::Confirm(None));
    std::thread::sleep(SHORT);
    assert_eq!((test.compositor.asked(), test.scale()), (1, 2.0));
    test.compositor.plug(monitor);
    test.wait_until(|compositor| compositor.screen("eDP-1").scale == 1.0);
    assert_eq!(test.compositor.asked(), 2);
}

#[test]
fn a_monitor_that_does_not_come_back_is_not_waited_for() {
    let mut test = Test::ready(SHORT);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    let monitor = test.compositor.unplug("DP-1");
    assert_eq!(test.next_other(), Event::Confirm(None));
    // The user goes on without it
    test.apply_scale(1.25);
    assert_eq!(test.next_other(), Event::Applied(true));
    test.service().keep();
    assert_eq!(test.next_other(), Event::Confirm(None));
    test.compositor.plug(monitor);
    std::thread::sleep(SHORT);
    assert_eq!(test.scale(), 1.25);
    // And neither is it at the end
    let start = Instant::now();
    test.service = None;
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_compositor_without_the_protocol_offers_nothing() {
    let test = Test::with(Vec::new(), LONG);
    assert!(test.events.recv_timeout(SHORT).is_err());
    test.service().apply(Vec::new());
    test.service().revert();
}

#[test]
fn the_end_of_the_compositor_is_noticed() {
    let mut test = Test::ready(LONG);
    test.apply_scale(2.0);
    assert_eq!(test.next_other(), Event::Applied(true));
    let dir = tempfile::tempdir().unwrap();
    test.compositor = Compositor::start(&dir.path().join("wayland"), Vec::new());
    assert_eq!(test.next_other(), Event::Confirm(None));
    assert_eq!(test.next_other(), Event::Available(false));
}
