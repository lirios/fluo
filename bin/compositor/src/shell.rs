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

struct Shell {
    display: DisplayHandle,
    socket_name: OsString,
    shell_path: PathBuf,
    child: Option<Child>,
    restarts: RestartPolicy,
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
        let mut command = Command::new("quickshell");
        command
            .arg("-p")
            .arg(&self.shell_path)
            // The shell ends the session by terminating this process
            .env("FLUO_COMPOSITOR_PID", std::process::id().to_string())
            // Connect to the private socket instead of the public one
            .env("WAYLAND_SOCKET", fd.to_string())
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
                fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty()).map_err(io::Error::from)
            });
        }
        let child = command.spawn()?;
        println!("Started quickshell (pid {})", child.id());
        self.child = Some(child);
        Ok(())
    }

    // Returns the next timeout, or drops the timer once the limit is hit
    fn exited(&mut self) -> TimeoutAction {
        let Some(delay) = self.restarts.exited(Instant::now()) else {
            eprintln!(
                "quickshell exited {} times within {}s, giving up",
                self.restarts.recent(),
                RESTART_WINDOW.as_secs()
            );
            return TimeoutAction::Drop;
        };

        eprintln!(
            "Restarting quickshell in {delay:?} ({}/{MAX_RESTARTS})",
            self.restarts.recent()
        );
        TimeoutAction::ToDuration(delay)
    }

    fn tick(&mut self, locked: bool) -> TimeoutAction {
        let Some(child) = self.child.as_mut() else {
            return match self.spawn(locked) {
                Ok(()) => TimeoutAction::ToDuration(POLL_INTERVAL),
                Err(error) => {
                    eprintln!("Could not start quickshell: {error}");
                    self.exited()
                }
            };
        };

        match child.try_wait() {
            Ok(None) => TimeoutAction::ToDuration(POLL_INTERVAL),
            Ok(Some(status)) => {
                eprintln!("quickshell exited: {status}");
                self.child = None;
                self.exited()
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

// D-Bus activated apps get the bus daemon's environment, which still names the host display
fn update_activation_environment(socket_name: &OsString) {
    // Only fluo-session's private bus is ours to change; the host bus would redirect its apps
    if std::env::var_os("FLUO_SESSION_BUS").is_none() {
        return;
    }
    let mut wayland_display = OsString::from("WAYLAND_DISPLAY=");
    wayland_display.push(socket_name);
    match Command::new("dbus-update-activation-environment")
        .arg(wayland_display)
        .args(["XDG_SESSION_TYPE=wayland", "QT_QPA_PLATFORM=wayland"])
        .status()
    {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("dbus-update-activation-environment failed: {status}"),
        Err(error) => eprintln!("Could not run dbus-update-activation-environment: {error}"),
    }
}

/// Starts quickshell on a private Wayland connection and restarts it when it exits
pub(crate) fn supervise<D: 'static>(
    handle: &LoopHandle<'static, D>,
    display: DisplayHandle,
    socket_name: OsString,
    is_locked: impl Fn(&mut D) -> bool + 'static,
) -> Result<(), Box<dyn Error>> {
    update_activation_environment(&socket_name);
    let mut shell = Shell {
        display,
        socket_name,
        shell_path: shell_path(),
        child: None,
        restarts: RestartPolicy::default(),
    };
    handle.insert_source(Timer::immediate(), move |_, _, data| {
        shell.tick(is_locked(data))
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
