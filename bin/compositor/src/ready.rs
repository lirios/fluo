// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tells fluo-session that Fluo accepts clients.
//!
//! The session passes the write end of a pipe in `FLUO_READY_FD` and reads
//! `KEY=VALUE` lines from it until it is closed. The first `WAYLAND_DISPLAY`
//! line means the compositor is ready.

use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Write},
    os::{
        fd::{BorrowedFd, FromRawFd, OwnedFd, RawFd},
        unix::ffi::OsStrExt,
    },
};

use smithay::reexports::rustix::io::{FdFlags, fcntl_getfd, fcntl_setfd};

const READY_FD: &str = "FLUO_READY_FD";

/// The pipe to fluo-session, if Fluo was started by it
pub(crate) struct Ready(Option<File>);

impl Ready {
    /// Takes the pipe named by the environment, before any child can inherit it
    pub(crate) fn from_env() -> Self {
        match std::env::var_os(READY_FD) {
            Some(value) => Self::from_value(&value),
            None => Self(None),
        }
    }

    fn from_value(value: &OsStr) -> Self {
        let file = parse_fd(value).and_then(|fd| match take_fd(fd) {
            Ok(fd) => Some(File::from(fd)),
            Err(error) => {
                eprintln!("Ignoring {READY_FD}={}: {error}", value.to_string_lossy());
                None
            }
        });
        Self(file)
    }

    /// Sends the name of the listening socket and closes the pipe
    pub(crate) fn notify(&mut self, socket_name: &OsStr) {
        let Some(mut file) = self.0.take() else {
            return;
        };
        if let Err(error) = file.write_all(&ready_line(socket_name)) {
            eprintln!("Could not tell fluo-session that Fluo is ready: {error}");
        }
    }
}

fn parse_fd(value: &OsStr) -> Option<RawFd> {
    // The standard streams are never the pipe
    let fd = value.to_str()?.parse::<RawFd>().ok().filter(|fd| *fd > 2);
    if fd.is_none() {
        eprintln!("Ignoring invalid {READY_FD}={}", value.to_string_lossy());
    }
    fd
}

fn take_fd(fd: RawFd) -> io::Result<OwnedFd> {
    // SAFETY: the descriptor is only borrowed to check that it is open
    fcntl_getfd(unsafe { BorrowedFd::borrow_raw(fd) })?;
    // SAFETY: the session handed this descriptor to Fluo, and nothing else here uses it
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // Quickshell and the apps it starts must not keep the pipe open
    fcntl_setfd(&fd, FdFlags::CLOEXEC)?;
    Ok(fd)
}

// One write, so that the session never reads half a line
fn ready_line(socket_name: &OsStr) -> Vec<u8> {
    let mut line = b"WAYLAND_DISPLAY=".to_vec();
    line.extend_from_slice(socket_name.as_bytes());
    line.push(b'\n');
    line
}

#[cfg(test)]
mod tests {
    use std::{
        io::Read,
        os::fd::{AsRawFd, IntoRawFd},
    };

    use super::*;

    #[test]
    fn writes_the_socket_name_and_closes_the_pipe() {
        let (mut reader, writer) = std::io::pipe().unwrap();
        let fd = OwnedFd::from(writer).into_raw_fd();
        let mut ready = Ready::from_value(OsStr::new(&fd.to_string()));
        assert!(ready.0.is_some());

        ready.notify(OsStr::new("wayland-7"));

        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        assert_eq!(text, "WAYLAND_DISPLAY=wayland-7\n");
    }

    #[test]
    fn takes_the_pipe_away_from_children() {
        let (_reader, writer) = std::io::pipe().unwrap();
        let fd = OwnedFd::from(writer).into_raw_fd();
        let ready = Ready::from_value(OsStr::new(&fd.to_string()));
        let file = ready.0.as_ref().unwrap();
        assert_eq!(file.as_raw_fd(), fd);
        assert!(fcntl_getfd(file).unwrap().contains(FdFlags::CLOEXEC));
    }

    #[test]
    fn ignores_invalid_descriptors() {
        for value in ["", "abc", "-1", "1", "2", "1048575"] {
            assert!(Ready::from_value(OsStr::new(value)).0.is_none(), "{value}");
        }
    }

    #[test]
    fn without_a_pipe_notify_does_nothing() {
        Ready(None).notify(OsStr::new("wayland-1"));
    }
}
