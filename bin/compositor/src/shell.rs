// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::VecDeque,
    error::Error,
    ffi::OsString,
    io,
    os::{
        fd::AsRawFd,
        unix::{net::UnixStream, process::CommandExt},
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::reexports::{
    calloop::{
        LoopHandle,
        timer::{TimeoutAction, Timer},
    },
    rustix::{
        fd::BorrowedFd,
        io::{FdFlags, fcntl_setfd},
    },
    wayland_server::DisplayHandle,
};

use crate::handlers::ClientState;

const MAX_RESTARTS: usize = 5;
// Exits older than this no longer count against the restart limit.
const RESTART_WINDOW: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(500);
const MIN_DELAY: Duration = Duration::from_millis(500);
const MAX_DELAY: Duration = Duration::from_secs(8);

/// What the shell program is for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// The shell of a session, which lives as long as the compositor does
    Session,
    /// The greeter that greetd runs: the compositor lives as long as it does,
    /// and goes away with it
    Greeter,
}

struct Shell {
    display: DisplayHandle,
    socket_name: OsString,
    shell_path: PathBuf,
    child: Option<Child>,
    supervision: Supervision,
    // Set once nothing is left to supervise: the compositor must stop
    finished: Option<Result<(), String>>,
}

/// What follows a shell that exited
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Start it again after this long
    Restart(Duration),
    /// The shell did its job: stop the compositor
    Stop(Result<(), String>),
    /// Leave things as they are, without a shell
    GiveUp,
}

struct Supervision {
    role: Role,
    restarts: RestartPolicy,
}

impl Supervision {
    fn exited(&mut self, now: Instant, success: bool) -> Next {
        // The greeter is done once it has started the session, which it
        // reports by exiting
        if self.role == Role::Greeter && success {
            return Next::Stop(Ok(()));
        }
        match self.restarts.exited(now) {
            Some(delay) => Next::Restart(delay),
            // Without a greeter nobody can log in, and greetd starts it all
            // again when the compositor exits
            None if self.role == Role::Greeter => Next::Stop(Err(format!(
                "the greeter exited {} times within {}s",
                self.restarts.recent(),
                RESTART_WINDOW.as_secs()
            ))),
            None => Next::GiveUp,
        }
    }
}

#[derive(Default)]
struct RestartPolicy {
    exits: VecDeque<Instant>,
}

impl RestartPolicy {
    // Returns the delay before the next restart, or None once the limit is hit
    fn exited(&mut self, now: Instant) -> Option<Duration> {
        self.exits.push_back(now);
        while self
            .exits
            .front()
            .is_some_and(|time| now.duration_since(*time) > RESTART_WINDOW)
        {
            self.exits.pop_front();
        }

        let recent = self.exits.len();
        (recent <= MAX_RESTARTS).then(|| (MIN_DELAY * 2u32.pow(recent as u32 - 1)).min(MAX_DELAY))
    }

    fn recent(&self) -> usize {
        self.exits.len()
    }
}

impl Shell {
    // A restarted shell must put the lock screen back if the session is locked
    fn spawn(&mut self, locked: bool) -> io::Result<()> {
        // The shell gets its own connection instead of the public listening socket
        let (server, client) = UnixStream::pair()?;
        self.display
            .insert_client(server, Arc::new(ClientState::shell()))?;
        let fd = client.as_raw_fd();
        // The link to the compositor is a connection of its own, which Qt
        // knows nothing about: see docs/architecture/shell-link.md
        let (link_server, link_client) = UnixStream::pair()?;
        self.display
            .insert_client(link_server, Arc::new(ClientState::shell()))?;
        let link_fd = link_client.as_raw_fd();
        let mut command = Command::new("quickshell");
        command
            .arg("-p")
            .arg(&self.shell_path)
            // The shell ends the session by terminating this process
            .env("FLUO_COMPOSITOR_PID", std::process::id().to_string())
            // Connect to the private socket instead of the public one
            .env("WAYLAND_SOCKET", fd.to_string())
            // The private connection for fluo_shell_v1, which applications must not inherit
            .env("FLUO_SHELL_SOCKET", link_fd.to_string())
            // Apps launched by the shell inherit this and must connect to Fluo, not the parent session
            .env("WAYLAND_DISPLAY", &self.socket_name)
            // Set the session type to Wayland so that applications know where they are running
            .env("XDG_SESSION_TYPE", "wayland")
            // Set the platform to Wayland so that Qt apps use the Wayland platform plugin
            .env("QT_QPA_PLATFORM", "wayland")
            // Unset the notification socket so that apps launched by the shell don't send notifications to the parent session
            .env_remove("NOTIFY_SOCKET")
            // The pipe to fluo-session is Fluo's own, and is closed for children
            .env_remove("FLUO_READY_FD")
            // Read once by the shell when it starts
            .env("FLUO_SESSION_LOCKED", if locked { "1" } else { "0" })
            .stdin(Stdio::null());
        // SAFETY: only async-signal-safe fcntl runs between fork and exec
        unsafe {
            command.pre_exec(move || {
                for fd in [fd, link_fd] {
                    fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty())
                        .map_err(io::Error::from)?;
                }
                Ok(())
            });
        }
        let child = command.spawn()?;
        println!("Started quickshell (pid {})", child.id());
        self.child = Some(child);
        Ok(())
    }

    // Returns the next timeout, or drops the timer once the limit is hit
    fn exited(&mut self, success: bool) -> TimeoutAction {
        match self.supervision.exited(Instant::now(), success) {
            Next::Restart(delay) => {
                eprintln!(
                    "Restarting quickshell in {delay:?} ({}/{MAX_RESTARTS})",
                    self.supervision.restarts.recent()
                );
                TimeoutAction::ToDuration(delay)
            }
            Next::Stop(result) => {
                self.finished = Some(result);
                TimeoutAction::Drop
            }
            Next::GiveUp => {
                eprintln!(
                    "quickshell exited {} times within {}s, giving up",
                    self.supervision.restarts.recent(),
                    RESTART_WINDOW.as_secs()
                );
                TimeoutAction::Drop
            }
        }
    }

    fn tick(&mut self, locked: bool) -> TimeoutAction {
        let Some(child) = self.child.as_mut() else {
            return match self.spawn(locked) {
                Ok(()) => TimeoutAction::ToDuration(POLL_INTERVAL),
                Err(error) => {
                    eprintln!("Could not start quickshell: {error}");
                    self.exited(false)
                }
            };
        };

        match child.try_wait() {
            Ok(None) => TimeoutAction::ToDuration(POLL_INTERVAL),
            Ok(Some(status)) => {
                eprintln!("quickshell exited: {status}");
                self.child = None;
                self.exited(status.success())
            }
            Err(error) => {
                eprintln!("Could not wait for quickshell: {error}");
                TimeoutAction::ToDuration(POLL_INTERVAL)
            }
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// FLUO_SHELL_PATH overrides the installed location, falling back to ./shell for development
fn shell_path() -> PathBuf {
    if let Some(path) = std::env::var_os("FLUO_SHELL_PATH") {
        return path.into();
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            let installed = exe.parent()?.parent()?.join("share/fluo/shell");
            installed.is_dir().then_some(installed)
        })
        .unwrap_or_else(|| PathBuf::from("shell"))
}

// The greeter is another entry point of the shell. FLUO_GREETER_PATH
// overrides it, as FLUO_SHELL_PATH does the shell.
fn greeter_path() -> PathBuf {
    if let Some(path) = std::env::var_os("FLUO_GREETER_PATH") {
        return path.into();
    }
    shell_path().join("greeter.qml")
}

/// Starts quickshell on a private Wayland connection and restarts it when it
/// exits. For a greeter, `stop` is called when it is time for the compositor to
/// end, with the reason if it is a failure.
pub(crate) fn supervise<D: 'static>(
    handle: &LoopHandle<'static, D>,
    display: DisplayHandle,
    socket_name: OsString,
    role: Role,
    is_locked: impl Fn(&mut D) -> bool + 'static,
    stop: impl Fn(&mut D, Option<Box<dyn Error>>) + 'static,
) -> Result<(), Box<dyn Error>> {
    let mut shell = Shell {
        display,
        socket_name,
        shell_path: match role {
            Role::Session => shell_path(),
            Role::Greeter => greeter_path(),
        },
        child: None,
        supervision: Supervision {
            role,
            restarts: RestartPolicy::default(),
        },
        finished: None,
    };
    handle.insert_source(Timer::immediate(), move |_, _, data| {
        // A greeter never starts locked: it is what stands in front of a login
        let action = shell.tick(role == Role::Session && is_locked(data));
        if let Some(result) = shell.finished.take() {
            stop(data, result.err().map(Into::into));
        }
        action
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_doubles_up_to_the_cap() {
        let mut policy = RestartPolicy::default();
        let now = Instant::now();
        let delays: Vec<_> = (0..MAX_RESTARTS)
            .map(|_| policy.exited(now).unwrap())
            .collect();
        assert_eq!(
            delays,
            [500, 1000, 2000, 4000, 8000].map(Duration::from_millis)
        );
    }

    #[test]
    fn gives_up_after_the_restart_limit() {
        let mut policy = RestartPolicy::default();
        let now = Instant::now();
        for _ in 0..MAX_RESTARTS {
            assert!(policy.exited(now).is_some());
        }
        assert!(policy.exited(now).is_none());
    }

    fn supervision(role: Role) -> Supervision {
        Supervision {
            role,
            restarts: RestartPolicy::default(),
        }
    }

    #[test]
    fn a_session_shell_is_restarted_and_then_left() {
        let mut supervision = supervision(Role::Session);
        let now = Instant::now();
        // Even a clean exit: the session ends by terminating the compositor
        assert_eq!(supervision.exited(now, true), Next::Restart(MIN_DELAY));
        for _ in 1..MAX_RESTARTS {
            supervision.exited(now, false);
        }
        assert_eq!(supervision.exited(now, false), Next::GiveUp);
    }

    #[test]
    fn a_greeter_that_exits_cleanly_ends_the_compositor() {
        let mut supervision = supervision(Role::Greeter);
        assert_eq!(supervision.exited(Instant::now(), true), Next::Stop(Ok(())));
    }

    #[test]
    fn a_greeter_that_keeps_failing_ends_the_compositor_with_an_error() {
        let mut supervision = supervision(Role::Greeter);
        let now = Instant::now();
        assert_eq!(supervision.exited(now, false), Next::Restart(MIN_DELAY));
        for _ in 1..MAX_RESTARTS {
            supervision.exited(now, false);
        }
        assert!(matches!(supervision.exited(now, false), Next::Stop(Err(_))));
    }

    #[test]
    fn old_exits_leave_the_window() {
        let mut policy = RestartPolicy::default();
        let start = Instant::now();
        for _ in 0..MAX_RESTARTS {
            policy.exited(start);
        }
        let later = start + RESTART_WINDOW + Duration::from_secs(1);
        assert_eq!(policy.exited(later), Some(MIN_DELAY));
        assert_eq!(policy.recent(), 1);
    }
}
