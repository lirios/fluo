// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! How long the user has been away, and what waits for that: the clients of
//! `ext-idle-notify-v1`, and, on a console, setting logind's idle hint,
//! blanking the screen, locking it and suspending.
//!
//! Idle inhibitors hold these back: those of `idle-inhibit-unstable-v1` on
//! surfaces that can be seen, and logind's `idle` locks.

use std::time::{Duration, Instant};

use fluo_logind::What;
use smithay::{
    desktop::{find_popup_root_surface, layer_map_for_output},
    reexports::{
        wayland_protocols::ext::idle_notify::v1::server::ext_idle_notification_v1::ExtIdleNotificationV1,
        wayland_server::{Resource, protocol::wl_surface::WlSurface},
    },
    wayland::compositor::get_parent,
};

use crate::{input::BackendRequest, state::Aurora};

/// What waits for the user to stay away
struct Watch<K> {
    key: K,
    timeout: Duration,
    /// When it started to wait
    since: Instant,
    /// Not to be done before, when asked to look again
    not_before: Instant,
    /// Counts input only, whatever inhibits idling
    ignores_inhibitors: bool,
    idle: bool,
}

/// Which of the things that wait for the user to stay away are due
pub(crate) struct Tracker<K> {
    /// The last input
    input: Instant,
    /// The last input, or the end of the last inhibition
    active: Instant,
    inhibited: bool,
    watches: Vec<Watch<K>>,
}

impl<K: Clone + PartialEq> Tracker<K> {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            input: now,
            active: now,
            inhibited: false,
            watches: Vec::new(),
        }
    }

    pub(crate) fn add(
        &mut self,
        key: K,
        timeout: Duration,
        ignores_inhibitors: bool,
        now: Instant,
    ) {
        self.watches.push(Watch {
            key,
            timeout,
            since: now,
            not_before: now,
            ignores_inhibitors,
            idle: false,
        });
    }

    /// Removes the watches that `gone` picks, and returns those that were idle
    pub(crate) fn remove(&mut self, gone: impl Fn(&K) -> bool) -> Vec<K> {
        let idle = self
            .watches
            .iter()
            .filter(|watch| watch.idle && gone(&watch.key))
            .map(|watch| watch.key.clone())
            .collect();
        self.watches.retain(|watch| !gone(&watch.key));
        idle
    }

    /// The user did something. Returns what was idle, and is not anymore.
    pub(crate) fn activity(&mut self, now: Instant) -> Vec<K> {
        self.input = now;
        self.active = now;
        self.wake(|_| true)
    }

    /// Returns what an inhibition that starts wakes up, of what `wakes` says
    /// it may. Once it ends, waiting starts over.
    pub(crate) fn set_inhibited(
        &mut self,
        inhibited: bool,
        now: Instant,
        wakes: impl Fn(&K) -> bool,
    ) -> Vec<K> {
        if std::mem::replace(&mut self.inhibited, inhibited) == inhibited {
            return Vec::new();
        }
        if !inhibited {
            self.active = now;
            return Vec::new();
        }
        self.wake(|watch| !watch.ignores_inhibitors && wakes(&watch.key))
    }

    fn wake(&mut self, which: impl Fn(&Watch<K>) -> bool) -> Vec<K> {
        let mut woken = Vec::new();
        for watch in &mut self.watches {
            if watch.idle && which(watch) {
                watch.idle = false;
                woken.push(watch.key.clone());
            }
        }
        woken
    }

    /// Whether what waits for `key` was due, and still is
    pub(crate) fn is_idle(&self, key: &K) -> bool {
        self.watches
            .iter()
            .any(|watch| watch.key == *key && watch.idle)
    }

    /// Makes a watch that was due wait some more
    pub(crate) fn retry(&mut self, key: &K, wait: Duration, now: Instant) {
        for watch in self.watches.iter_mut().filter(|watch| watch.key == *key) {
            watch.idle = false;
            watch.not_before = now + wait;
        }
    }

    /// For how long there was nothing to keep the session from being idle
    pub(crate) fn idle_for(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.active)
    }

    /// When a watch is due, unless it cannot become so
    fn due(&self, watch: &Watch<K>) -> Option<Instant> {
        let since = if watch.ignores_inhibitors {
            self.input
        } else if self.inhibited {
            return None;
        } else {
            self.active
        };
        if watch.idle {
            return None;
        }
        Some((since.max(watch.since) + watch.timeout).max(watch.not_before))
    }

    /// What became idle by `now`, the shortest timeout first
    pub(crate) fn tick(&mut self, now: Instant) -> Vec<K> {
        let mut due: Vec<(Instant, usize)> = self
            .watches
            .iter()
            .enumerate()
            .filter_map(|(index, watch)| Some((self.due(watch)?, index)))
            .filter(|(at, _)| *at <= now)
            .collect();
        due.sort();
        due.into_iter()
            .map(|(_, index)| {
                self.watches[index].idle = true;
                self.watches[index].key.clone()
            })
            .collect()
    }

    /// When [`Tracker::tick`] next has something to say
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        self.watches
            .iter()
            .filter_map(|watch| self.due(watch))
            .min()
    }
}

/// What the compositor itself does when the user stays away
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Tell logind that the session is idle
    Hint,
    /// Lower the backlight, as a warning that the screen is about to blank
    Dim,
    /// Turn the screen off
    Blank,
    Lock,
    Suspend,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Watched {
    Stage(Stage),
    Client(ExtIdleNotificationV1),
}

pub(crate) struct Idle {
    pub(crate) tracker: Tracker<Watched>,
    /// The surface of each inhibitor of `idle-inhibit-unstable-v1`
    pub(crate) inhibitors: Vec<WlSurface>,
    /// What logind's locks hold back
    pub(crate) blocked: What,
}

impl Idle {
    pub(crate) fn new() -> Self {
        Self {
            tracker: Tracker::new(Instant::now()),
            inhibitors: Vec::new(),
            blocked: What::empty(),
        }
    }
}

impl Aurora {
    /// The user did something.
    pub(crate) fn idle_activity(&mut self, now: Instant) {
        for watched in self.idle.tracker.activity(now) {
            self.tell_idle(watched, false);
        }
    }

    /// Does what is due by `now`.
    pub(crate) fn idle_tick(&mut self, now: Instant) {
        for watched in self.idle.tracker.tick(now) {
            self.tell_idle(watched, true);
        }
    }

    /// Looks whether anything inhibits idling: inhibitors come and go, and so
    /// do the surfaces they are on.
    pub(crate) fn update_idle_inhibition(&mut self, now: Instant) {
        self.idle.inhibitors.retain(Resource::is_alive);
        let inhibited = self.idle.blocked.contains(What::IDLE)
            || self
                .idle
                .inhibitors
                .iter()
                .any(|surface| self.is_shown(surface));
        // The screen does not come back on by itself, and stays locked. A dimmed
        // one is only about to blank, which is now held back.
        let blanked = self.idle.tracker.is_idle(&Watched::Stage(Stage::Blank));
        let woken = self
            .idle
            .tracker
            .set_inhibited(inhibited, now, |watched| match watched {
                Watched::Client(_) => true,
                Watched::Stage(Stage::Dim) => !blanked,
                Watched::Stage(_) => false,
            });
        for watched in woken {
            self.tell_idle(watched, false);
        }
    }

    /// Sets how long the user stays away before each stage, replacing what was
    /// set before. Empty, there are none.
    pub(crate) fn set_idle_stages(&mut self, stages: &[(Stage, Duration)], now: Instant) {
        let idle = self
            .idle
            .tracker
            .remove(|watched| matches!(watched, Watched::Stage(_)));
        for watched in idle {
            self.tell_idle(watched, false);
        }
        for &(stage, timeout) in stages {
            self.idle
                .tracker
                .add(Watched::Stage(stage), timeout, false, now);
        }
    }

    fn tell_idle(&mut self, watched: Watched, idle: bool) {
        match watched {
            Watched::Stage(stage) => self
                .backend_requests
                .push(BackendRequest::Idle { stage, idle }),
            Watched::Client(notification) if idle => notification.idled(),
            Watched::Client(notification) => notification.resumed(),
        }
    }

    /// Whether the user can see a surface: of the lock screen while locked,
    /// and else of a window that is not minimized or of a layer surface
    fn is_shown(&self, surface: &WlSurface) -> bool {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if self.is_locked() {
            return self.lock_surface() == Some(root);
        }
        if let Some(popup) = self.popups.find_popup(&root) {
            let Ok(popup_root) = find_popup_root_surface(&popup) else {
                return false;
            };
            root = popup_root;
        }
        let window = self
            .space
            .elements()
            .any(|window| window.surface().as_ref() == Some(&root));
        window
            || self.space.outputs().any(|output| {
                layer_map_for_output(output)
                    .layers()
                    .any(|layer| layer.wl_surface() == &root)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn tracker() -> (Tracker<&'static str>, Instant) {
        let start = Instant::now();
        let mut tracker = Tracker::new(start);
        tracker.add("blank", seconds(10), false, start);
        tracker.add("notify", seconds(5), false, start);
        tracker.add("input", seconds(20), true, start);
        (tracker, start)
    }

    #[test]
    fn things_become_due_after_their_time_without_input() {
        let (mut tracker, start) = tracker();
        assert_eq!(tracker.next_deadline(), Some(start + seconds(5)));
        assert!(tracker.tick(start + seconds(4)).is_empty());
        assert_eq!(
            tracker.tick(start + seconds(30)),
            ["notify", "blank", "input"]
        );
        // Only once
        assert!(tracker.tick(start + seconds(40)).is_empty());
        assert_eq!(tracker.next_deadline(), None);

        let back = start + seconds(50);
        assert_eq!(tracker.activity(back), ["blank", "notify", "input"]);
        assert!(tracker.activity(back).is_empty());
        assert_eq!(tracker.next_deadline(), Some(back + seconds(5)));
    }

    #[test]
    fn inhibitors_hold_back_all_but_what_counts_input_only() {
        let (mut tracker, start) = tracker();
        assert_eq!(tracker.tick(start + seconds(6)), ["notify"]);
        // What may be woken is, and the rest stays as it is
        let woken = tracker.set_inhibited(true, start + seconds(7), |key| *key == "notify");
        assert_eq!(woken, ["notify"]);
        assert_eq!(tracker.next_deadline(), Some(start + seconds(20)));
        assert_eq!(tracker.tick(start + seconds(60)), ["input"]);

        // The wait starts over once it ends
        let end = start + seconds(100);
        assert!(tracker.set_inhibited(false, end, |_| true).is_empty());
        assert!(tracker.tick(end + seconds(4)).is_empty());
        assert_eq!(tracker.tick(end + seconds(10)), ["notify", "blank"]);
        assert_eq!(tracker.idle_for(end + seconds(10)), seconds(10));
    }

    #[test]
    fn a_new_watch_waits_its_whole_time() {
        let start = Instant::now();
        let mut tracker = Tracker::new(start);
        let later = start + seconds(100);
        tracker.add("late", seconds(10), false, later);
        assert!(tracker.tick(later + seconds(9)).is_empty());
        assert_eq!(tracker.tick(later + seconds(10)), ["late"]);
        assert_eq!(tracker.remove(|key| *key == "late"), ["late"]);
        assert_eq!(tracker.next_deadline(), None);
    }

    #[test]
    fn a_watch_can_be_made_to_wait_some_more() {
        let (mut tracker, start) = tracker();
        assert_eq!(tracker.tick(start + seconds(10)), ["notify", "blank"]);
        tracker.retry(&"blank", seconds(60), start + seconds(10));
        assert!(tracker.tick(start + seconds(69)).contains(&"input"));
        assert_eq!(tracker.tick(start + seconds(70)), ["blank"]);
    }
}
