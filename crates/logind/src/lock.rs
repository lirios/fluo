// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screen lock of a login session: what logind asks of the shell, and what
//! the shell tells logind.
//!
//! logind asks the session to lock or unlock, as `loginctl` does and as
//! `ScreenSaver.Lock` does, and announces that the system is about to sleep,
//! which is the time to lock. The shell tells logind whether the screen is
//! locked, with the locked hint. [`ScreenLock`] does both, and holds sleep back
//! until the screen is locked: see [`crate::sleep`].

use std::sync::Arc;

use async_channel::Sender;
use futures_util::{StreamExt, stream};
use zbus::Connection;

use crate::{
    Inhibitor, Login, Mode, What, inhibit,
    sleep::{LOCK_TIMEOUT, LockBeforeSleep, Step},
};

/// What logind asks of the shell
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Lock the screen: logind was asked to, or the system is about to sleep
    Lock,
    /// Unlock it, which logind checks with polkit
    Unlock,
}

type Callback = dyn Fn(Request) -> bool + Send + Sync;

/// Follows a login session until it is dropped
pub struct ScreenLock {
    hints: Sender<bool>,
}

impl ScreenLock {
    /// Starts following the login session `session_id`, such as
    /// `$XDG_SESSION_ID`, with a task on the connection's executor.
    ///
    /// `requests` gets what logind asks, from that task, and returns whether it
    /// still wants to know. Fails if logind has no such session.
    pub async fn follow(
        connection: &Connection,
        session_id: &str,
        requests: impl Fn(Request) -> bool + Send + Sync + 'static,
    ) -> zbus::Result<ScreenLock> {
        let login = Login::connect_on(connection, Some(session_id)).await?;
        let (hints, hint_events) = async_channel::unbounded();
        let (timeouts, timeout_events) = async_channel::unbounded();
        let inputs = stream::select_all([
            hint_events
                .map(Input::Hint)
                .chain(stream::once(async { Input::Closed }))
                .boxed(),
            login
                .session
                .receive_lock_requested()
                .await?
                .map(|_| Input::Request(Request::Lock))
                .boxed(),
            login
                .session
                .receive_unlock_requested()
                .await?
                .map(|_| Input::Request(Request::Unlock))
                .boxed(),
            login
                .manager
                .receive_prepare_for_sleep()
                .await?
                .filter_map(|signal| async move {
                    signal
                        .args()
                        .ok()
                        .map(|args| Input::PrepareForSleep(args.start))
                })
                .boxed(),
            timeout_events.boxed(),
        ]);
        let task = Task {
            login,
            requests: Arc::new(requests),
            sleep: LockBeforeSleep::new(),
            inhibitor: None,
            timeouts,
            timeout: 0,
            listening: true,
            executor: connection.clone(),
        };
        connection
            .executor()
            .spawn(task.run(inputs), "fluo-logind screen lock")
            .detach();
        Ok(ScreenLock { hints })
    }

    /// Tells logind whether the screen is locked, which the lock screen does
    /// once the compositor confirms the lock. Returns false when the task is
    /// not running any more.
    pub fn set_locked_hint(&self, locked: bool) -> bool {
        self.hints.try_send(locked).is_ok()
    }
}

enum Input {
    Hint(bool),
    Closed,
    Request(Request),
    PrepareForSleep(bool),
    /// The generation of the timeout that went off
    Timeout(u64),
}

struct Task {
    login: Login,
    requests: Arc<Callback>,
    sleep: LockBeforeSleep,
    inhibitor: Option<Inhibitor>,
    timeouts: Sender<Input>,
    /// Which timeout counts: an older one that goes off is ignored
    timeout: u64,
    listening: bool,
    executor: Connection,
}

impl Task {
    async fn run(mut self, mut inputs: impl futures_util::Stream<Item = Input> + Unpin) {
        let steps = self.sleep.login_found();
        self.steps(steps).await;

        while let Some(input) = inputs.next().await {
            match input {
                Input::Closed => break,
                Input::Hint(locked) => {
                    if let Err(error) = self.login.session.set_locked_hint(locked).await {
                        eprintln!("Could not set the locked hint: {error}");
                    }
                    let steps = self.sleep.locked_hint(locked);
                    self.steps(steps).await;
                }
                Input::Request(request) => self.request(request),
                Input::PrepareForSleep(start) => {
                    let steps = self.sleep.prepare_for_sleep(start);
                    self.steps(steps).await;
                }
                Input::Timeout(generation) if generation == self.timeout => {
                    eprintln!("The screen did not lock in time, letting the system sleep");
                    let steps = self.sleep.timed_out();
                    self.steps(steps).await;
                }
                Input::Timeout(_) => {}
            }
            if !self.listening {
                break;
            }
        }
    }

    async fn steps(&mut self, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::RequestLock => self.request(Request::Lock),
                Step::TakeInhibitor => self.take_inhibitor().await,
                Step::ReleaseInhibitor => {
                    self.stop_timeout();
                    self.inhibitor = None;
                }
                Step::StartTimeout => self.start_timeout(),
                Step::StopTimeout => self.stop_timeout(),
            }
        }
    }

    fn request(&mut self, request: Request) {
        if self.listening {
            self.listening = (self.requests)(request);
        }
    }

    async fn take_inhibitor(&mut self) {
        let taken = inhibit(
            &self.login.manager,
            What::SLEEP,
            "Fluo/Sleep",
            "Fluo locks the screen before sleep",
            Mode::Delay,
        )
        .await;
        match taken {
            // Too late if the system already began to sleep
            Ok(inhibitor) if self.sleep.inhibitor_taken() => self.inhibitor = Some(inhibitor),
            Ok(_) => {}
            Err(error) => eprintln!("Could not delay sleep: {error}"),
        }
    }

    fn start_timeout(&mut self) {
        self.timeout += 1;
        let (generation, timeouts) = (self.timeout, self.timeouts.clone());
        self.executor
            .executor()
            .spawn(
                async move {
                    async_io::Timer::after(LOCK_TIMEOUT).await;
                    let _ = timeouts.send(Input::Timeout(generation)).await;
                },
                "fluo-logind lock timeout",
            )
            .detach();
    }

    fn stop_timeout(&mut self) {
        // The timeout that is running is now an old one
        self.timeout += 1;
    }
}
