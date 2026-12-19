// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod autostart;
mod battery;
mod compositor;
mod cookies;
mod environment;
mod greeter;
mod launcher;
mod locale;
mod logind;
mod manager;
mod powermanagement;
mod process;
mod screensaver;
mod session;
mod sessions;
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

use crate::environment::{BUS_MARKER, Environment};

/// The Fluo session manager
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Do not use systemd --user to start the graphical session
    #[arg(long)]
    no_systemd: bool,

    /// Run the login screen for greetd instead of a session
    #[arg(long, conflicts_with_all = ["no_systemd", "logout"])]
    greeter: bool,

    /// Ask the running session to log out
    #[arg(long, conflicts_with = "no_systemd")]
    logout: bool,

    /// Log out even if an application is holding it back
    #[arg(long, requires = "logout")]
    force: bool,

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
        return logout(cli.force).unwrap_or_else(|error| {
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
    // A login screen has no use for a bus, so it does not start one
    if cli.greeter {
        return block_on(greeter::run(environment(nested), cli.args));
    }

    let private_bus = is_set(BUS_MARKER);
    // The bus of the desktop Fluo runs in would activate apps on that desktop
    if !private_bus && (nested || !is_set("DBUS_SESSION_BUS_ADDRESS")) {
        let error = run_on_private_bus();
        eprintln!("fluo-session: could not start dbus-run-session: {error}");
        return ExitCode::FAILURE;
    }

    let options = session::Options {
        no_systemd: cli.no_systemd,
        nested,
        private_bus,
        compositor_args: cli.args,
    };
    block_on(session::run(environment(nested), options))
}

// The environment for what runs, of which this process needs the install
// directories before it reads any settings
fn environment(nested: bool) -> Environment {
    let env = Environment::from_process(nested);
    // SAFETY: only main calls this, before it builds the runtime, so this is
    // the only thread
    unsafe { env.export_install_dirs() };
    env
}

fn block_on(future: impl Future<Output = ExitCode>) -> ExitCode {
    match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime.block_on(future),
        Err(error) => session::fail(error),
    }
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

fn logout(force: bool) -> zbus::Result<ExitCode> {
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
        if force { "ForceLogout" } else { "Logout" },
        &(),
    )?;
    Ok(ExitCode::SUCCESS)
}
