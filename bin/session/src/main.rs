// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod autostart;
mod compositor;
mod environment;
mod launcher;
mod locale;
mod logind;
mod manager;
mod process;
mod screensaver;
mod session;
mod systemd;

use std::{
    env,
    ffi::OsString,
    io,
    os::unix::process::CommandExt,
    process::{Command, ExitCode},
    time::Duration,
};

use clap::Parser;

use crate::environment::BUS_MARKER;

/// The Fluo session manager
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Do not use systemd --user to start the graphical session
    #[arg(long)]
    no_systemd: bool,

    /// Ask the running session to log out
    #[arg(long, conflicts_with = "no_systemd")]
    logout: bool,

    /// Wait for the session to close this descriptor, then run the command
    #[arg(long, hide = true, value_name = "FD")]
    exec_after_fd: Option<i32>,

    /// Arguments for fluo-compositor
    #[arg(last = true, value_name = "COMPOSITOR_ARGS")]
    args: Vec<OsString>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(fd) = cli.exec_after_fd {
        return launcher::exec_after_fd(fd, &cli.args);
    }
    if cli.logout {
        return logout().unwrap_or_else(|error| {
            eprintln!("fluo-session: could not log out: {error}");
            ExitCode::FAILURE
        });
    }

    // Development builds may run as root, for containers
    if !cfg!(debug_assertions) && rustix::process::getuid().is_root() {
        eprintln!("fluo-session: refusing to run as root");
        return ExitCode::FAILURE;
    }

    let is_set = |name: &str| env::var_os(name).is_some_and(|value| !value.is_empty());
    let nested = is_set("WAYLAND_DISPLAY") || is_set("DISPLAY");
    let private_bus = is_set(BUS_MARKER);
    // The bus of the desktop Fluo runs in would activate apps on that desktop
    if !private_bus && (nested || !is_set("DBUS_SESSION_BUS_ADDRESS")) {
        let error = run_on_private_bus();
        eprintln!("fluo-session: could not start dbus-run-session: {error}");
        return ExitCode::FAILURE;
    }

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("fluo-session: {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(session::run(session::Options {
        no_systemd: cli.no_systemd,
        nested,
        private_bus,
        compositor_args: cli.args,
    }))
}

// Only returns on error
fn run_on_private_bus() -> io::Error {
    let exe = match env::current_exe() {
        Ok(exe) => exe,
        Err(error) => return error,
    };
    Command::new("dbus-run-session")
        .arg("--")
        .arg(exe)
        .args(env::args_os().skip(1))
        .env(BUS_MARKER, "1")
        .exec()
}

fn logout() -> zbus::Result<ExitCode> {
    let bus = zbus::blocking::connection::Builder::session()?
        .method_timeout(Duration::from_millis(2500))
        .build()?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&bus)?;
    // Nothing to do if the session is already gone
    if !dbus.name_has_owner(manager::NAME.try_into()?)? {
        return Ok(ExitCode::SUCCESS);
    }
    bus.call_method(
        Some(manager::NAME),
        manager::PATH,
        Some(manager::INTERFACE),
        "Logout",
        &(),
    )?;
    Ok(ExitCode::SUCCESS)
}
