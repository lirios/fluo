// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    env,
    ffi::OsString,
    io,
    os::unix::process::{CommandExt, ExitStatusExt},
    path::PathBuf,
    process::{Command, ExitCode, ExitStatus},
};

// Set once the session runs under its own D-Bus session bus; the compositor checks it too
const BUS_MARKER: &str = "FLUO_SESSION_BUS";

// FLUO_COMPOSITOR overrides the compositor next to this binary
fn compositor_path() -> OsString {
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

fn exit_code(status: ExitStatus) -> ExitCode {
    match (status.code(), status.signal()) {
        (Some(code), _) => ExitCode::from(code as u8),
        (None, Some(signal)) => ExitCode::from(128u8.saturating_add(signal as u8)),
        _ => ExitCode::FAILURE,
    }
}

fn run() -> io::Result<ExitCode> {
    if env::var_os(BUS_MARKER).is_none() {
        // The host session bus would route D-Bus activation of apps to the host desktop
        let error = Command::new("dbus-run-session")
            .arg("--")
            .arg(env::current_exe()?)
            .args(env::args_os().skip(1))
            .env(BUS_MARKER, "1")
            .exec();
        return Err(io::Error::new(
            error.kind(),
            format!("could not start dbus-run-session: {error}"),
        ));
    }

    let compositor = compositor_path();
    println!("Starting {}", compositor.to_string_lossy());
    let status = Command::new(&compositor)
        .args(env::args_os().skip(1))
        .status()
        .map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("could not start {}: {error}", compositor.to_string_lossy()),
            )
        })?;
    println!("Compositor exited: {status}");
    Ok(exit_code(status))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("fluo-session: {error}");
        ExitCode::FAILURE
    })
}
