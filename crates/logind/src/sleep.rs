// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Locking the screen before the system sleeps.
//!
//! The session holds a `sleep` delay inhibitor. When logind announces that the
//! system is about to sleep (`PrepareForSleep`), it asks its shell to lock, and
//! lets go of the inhibitor once the screen is locked, or after a while if the
//! shell does not lock. After waking up it takes the inhibitor again.
//!
//! [`LockBeforeSleep`] decides what to do, and the caller, [`crate::ScreenLock`],
//! does it and tells it what happened, so that nothing in it needs a bus or a
//! clock.

use std::time::Duration;

/// How long the shell has to lock the screen, which is less than logind waits
/// for delay inhibitors by default
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(2);

/// What the caller is to do
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Take the inhibitor, with [`crate::inhibit`], and then call
    /// [`LockBeforeSleep::inhibitor_taken`]
    TakeInhibitor,
    /// Let go of the inhibitor, and stop the timeout
    ReleaseInhibitor,
    /// Ask the shell to lock the screen
    RequestLock,
    /// Call [`LockBeforeSleep::timed_out`] after [`LOCK_TIMEOUT`]
    StartTimeout,
    /// There is no need for the timeout any more
    StopTimeout,
}

#[derive(Debug, Default)]
pub struct LockBeforeSleep {
    preparing: bool,
    locked: bool,
    holding: bool,
}

impl LockBeforeSleep {
    pub fn new() -> LockBeforeSleep {
        LockBeforeSleep::default()
    }

    /// The login session was found, so sleep can be delayed
    pub fn login_found(&mut self) -> Vec<Step> {
        self.take()
    }

    /// The shell says whether the screen is locked
    pub fn locked_hint(&mut self, locked: bool) -> Vec<Step> {
        self.locked = locked;
        if locked && self.preparing {
            return self.release();
        }
        Vec::new()
    }

    /// logind says that the system is about to sleep, or that it woke up
    pub fn prepare_for_sleep(&mut self, start: bool) -> Vec<Step> {
        self.preparing = start;
        if !start {
            let mut steps = vec![Step::StopTimeout];
            steps.extend(self.take());
            return steps;
        }
        let mut steps = vec![Step::RequestLock];
        if self.locked {
            steps.extend(self.release());
        } else {
            steps.push(Step::StartTimeout);
        }
        steps
    }

    /// The shell did not lock in time, so the system sleeps anyway
    pub fn timed_out(&mut self) -> Vec<Step> {
        self.release()
    }

    /// The inhibitor was taken. Returns whether to keep it, which is not the
    /// case if the system already began to sleep: it is too late.
    pub fn inhibitor_taken(&mut self) -> bool {
        if self.preparing {
            return false;
        }
        self.holding = true;
        true
    }

    fn take(&mut self) -> Vec<Step> {
        if self.holding {
            Vec::new()
        } else {
            vec![Step::TakeInhibitor]
        }
    }

    fn release(&mut self) -> Vec<Step> {
        self.holding = false;
        vec![Step::ReleaseInhibitor]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;

    /// A machine that holds the inhibitor, as after logging in
    fn holding() -> LockBeforeSleep {
        let mut sleep = LockBeforeSleep::new();
        assert_eq!(sleep.login_found(), [TakeInhibitor]);
        assert!(sleep.inhibitor_taken());
        sleep
    }

    #[test]
    fn the_inhibitor_is_taken_once() {
        let mut sleep = holding();
        assert_eq!(sleep.login_found(), []);
        assert_eq!(sleep.locked_hint(false), []);
    }

    #[test]
    fn sleep_waits_for_the_screen_to_lock() {
        let mut sleep = holding();
        assert_eq!(sleep.locked_hint(false), []);
        assert_eq!(sleep.prepare_for_sleep(true), [RequestLock, StartTimeout]);

        // The shell locks: the system may sleep
        assert_eq!(sleep.locked_hint(true), [ReleaseInhibitor]);

        // Waking up delays the next sleep again
        assert_eq!(sleep.prepare_for_sleep(false), [StopTimeout, TakeInhibitor]);
        assert!(sleep.inhibitor_taken());
    }

    #[test]
    fn a_screen_that_is_locked_does_not_hold_sleep_back() {
        let mut sleep = holding();
        // Locking while awake keeps the inhibitor
        assert_eq!(sleep.locked_hint(true), []);
        assert_eq!(
            sleep.prepare_for_sleep(true),
            [RequestLock, ReleaseInhibitor]
        );
    }

    #[test]
    fn a_screen_that_does_not_lock_does_not_keep_the_system_awake() {
        let mut sleep = holding();
        assert_eq!(sleep.prepare_for_sleep(true), [RequestLock, StartTimeout]);
        assert_eq!(sleep.timed_out(), [ReleaseInhibitor]);
        assert_eq!(sleep.prepare_for_sleep(false), [StopTimeout, TakeInhibitor]);
    }

    #[test]
    fn it_is_too_late_to_take_the_inhibitor_while_sleeping() {
        let mut sleep = LockBeforeSleep::new();
        assert_eq!(sleep.login_found(), [TakeInhibitor]);
        // The system began to sleep before logind answered
        assert_eq!(sleep.prepare_for_sleep(true), [RequestLock, StartTimeout]);
        assert!(!sleep.inhibitor_taken());
        // Which is retried after waking up
        assert_eq!(sleep.prepare_for_sleep(false), [StopTimeout, TakeInhibitor]);
        assert!(sleep.inhibitor_taken());
    }
}
