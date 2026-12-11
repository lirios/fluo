// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs fluo-compositor and learns from it where clients connect.
//!
//! The compositor gets the write end of a pipe in `FLUO_READY_FD`, and
//! writes `KEY=VALUE` lines to it. The first `WAYLAND_DISPLAY` line means it
//! accepts clients.

use std::{
    env,
    ffi::OsString,
    io,
    os::fd::{AsRawFd, BorrowedFd},
    path::PathBuf,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use rustix::{
    io::{FdFlags, fcntl_setfd},
    pipe::{PipeFlags, pipe_with},
    process::Pid,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::unix::pipe,
    process::{Child, Command},
    sync::mpsc,
};

use crate::{environment::Environment, process};

pub(crate) const READY_FD: &str = "FLUO_READY_FD";

/// Variables the compositor may set for the session
const ACCEPTED: &[&str] = &["WAYLAND_DISPLAY", "DISPLAY"];

/// FLUO_COMPOSITOR overrides the compositor next to this binary
fn path() -> OsString {
    if let Some(path) = env::var_os("FLUO_COMPOSITOR") {
        return path;
    }
    env::current_exe()
        .ok()
        .and_then(|exe| {
            let sibling = exe.parent()?.join("fluo-compositor");
            sibling.is_file().then_some(sibling)
        })
        .map_or_else(|| "fluo-compositor".into(), PathBuf::into_os_string)
}

pub(crate) struct Compositor {
    child: Child,
    pid: Option<Pid>,
    status: Option<ExitStatus>,
}

/// Starts the compositor, and returns the variables it sends
pub(crate) fn spawn(
    env: &Environment,
    args: &[OsString],
) -> io::Result<(Compositor, mpsc::UnboundedReceiver<(String, String)>)> {
    let path = path();
    let (reader, writer) = pipe_with(PipeFlags::CLOEXEC)?;
    let fd = writer.as_raw_fd();
    let mut command = Command::new(&path);
    command
        .args(args)
        .env_clear()
        .envs(env.iter())
        .env(READY_FD, fd.to_string())
        .stdin(Stdio::null())
        // Quickshell joins the group, and is stopped with the compositor
        .process_group(0);
    // SAFETY: only async-signal-safe fcntl runs between fork and exec
    unsafe {
        command.pre_exec(move || {
            fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty()).map_err(io::Error::from)
        });
    }
    let child = command.spawn().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("could not start {}: {error}", path.to_string_lossy()),
        )
    })?;
    // Only the compositor writes, so it closing the pipe ends the reading
    drop(writer);
    println!(
        "Started {} (pid {})",
        path.to_string_lossy(),
        child.id().unwrap_or(0)
    );

    let (sender, receiver) = mpsc::unbounded_channel();
    let lines = BufReader::new(pipe::Receiver::from_owned_fd(reader)?).lines();
    tokio::spawn(read_lines(lines, sender));

    let pid = process::pid_of(&child);
    let compositor = Compositor {
        child,
        pid,
        status: None,
    };
    Ok((compositor, receiver))
}

async fn read_lines(
    mut lines: tokio::io::Lines<BufReader<pipe::Receiver>>,
    sender: mpsc::UnboundedSender<(String, String)>,
) {
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => match parse_line(&line) {
                Some(var) => {
                    let _ = sender.send(var);
                }
                None => eprintln!("Ignoring {line:?} from the compositor"),
            },
            Ok(None) => return,
            Err(error) => {
                eprintln!("Could not read from the compositor: {error}");
                return;
            }
        }
    }
}

fn parse_line(line: &str) -> Option<(String, String)> {
    let (name, value) = line.split_once('=')?;
    (ACCEPTED.contains(&name) && !value.is_empty() && !value.contains('\0'))
        .then(|| (name.to_owned(), value.to_owned()))
}

impl Compositor {
    /// Waits for the compositor to exit; can be called again afterwards
    pub(crate) async fn wait(&mut self) -> io::Result<ExitStatus> {
        if let Some(status) = self.status {
            return Ok(status);
        }
        let status = self.child.wait().await?;
        self.status = Some(status);
        Ok(status)
    }

    /// Stops the compositor and what it started, if they still run
    pub(crate) async fn terminate(&mut self, timeout: Duration) {
        let Some(pid) = self.pid else {
            return;
        };
        // Reaping the compositor lets its group go away once Quickshell has quit
        let pids = [pid];
        let (_, status) = tokio::join!(process::terminate_groups(&pids, timeout), self.wait());
        if let Ok(status) = status {
            println!("Compositor exited: {status}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_display_variables() {
        assert_eq!(
            parse_line("WAYLAND_DISPLAY=wayland-1"),
            Some(("WAYLAND_DISPLAY".into(), "wayland-1".into()))
        );
        assert_eq!(
            parse_line("DISPLAY=:1"),
            Some(("DISPLAY".into(), ":1".into()))
        );
        assert_eq!(parse_line("WAYLAND_DISPLAY="), None);
        assert_eq!(parse_line("LD_PRELOAD=/tmp/x.so"), None);
        assert_eq!(parse_line("garbage"), None);
    }
}
