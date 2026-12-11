// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `io.liri.Fluo.Launcher`: starts applications for the shell.
//!
//! Applications get the session's environment. Under systemd each one runs in
//! a scope of its own, which logging out stops; otherwise the session stops
//! them itself.

use std::{
    collections::HashMap,
    ffi::OsString,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsRawFd, BorrowedFd, FromRawFd, RawFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::{ExitCode, Stdio},
    sync::Arc,
    time::Duration,
};

use fluo_xdg::desktop_entry::{self, DesktopEntry};
use rustix::{
    io::{FdFlags, fcntl_setfd},
    pipe::{PipeFlags, pipe_with},
};
use tokio::process::Command;
use zbus::{Connection, interface, zvariant::Value};

use crate::{
    environment::Environment,
    process::{Groups, Kind},
    session::State,
};

pub(crate) const NAME: &str = "io.liri.Fluo.Launcher";
pub(crate) const PATH: &str = "/io/liri/Fluo/Launcher";

// Long enough for a busy systemd, short enough not to keep the user waiting
const SCOPE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "io.liri.Fluo.Launcher.Error")]
pub(crate) enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    NotFound(String),
    NotReady(String),
    Failed(String),
}

pub(crate) struct Launcher {
    pub(crate) state: Arc<State>,
}

#[interface(name = "io.liri.Fluo.Launcher")]
impl Launcher {
    async fn launch_application(
        &self,
        #[zbus(connection)] connection: &Connection,
        app_id: &str,
        uris: Vec<String>,
    ) -> Result<(), Error> {
        self.launch(connection, app_id, None, &uris).await
    }

    async fn launch_action(
        &self,
        #[zbus(connection)] connection: &Connection,
        app_id: &str,
        action: &str,
    ) -> Result<(), Error> {
        self.launch(connection, app_id, Some(action), &[]).await
    }
}

impl Launcher {
    async fn launch(
        &self,
        connection: &Connection,
        app_id: &str,
        action: Option<&str>,
        uris: &[String],
    ) -> Result<(), Error> {
        let env = self
            .state
            .ready_env()
            .ok_or_else(|| Error::NotReady("the compositor is not ready yet".into()))?;
        let not_found = || Error::NotFound(format!("there is no application {app_id}"));
        let path = desktop_entry::find(app_id, &env.data_dirs()).ok_or_else(not_found)?;
        let entry = DesktopEntry::load(&path).map_err(|error| {
            Error::Failed(format!("could not read {}: {error}", path.display()))
        })?;
        if entry.boolean("Hidden") {
            return Err(not_found());
        }
        if let Some(action) = action
            && !entry.has_action(action)
        {
            return Err(Error::NotFound(format!("{app_id} has no action {action}")));
        }
        if entry.boolean("Terminal") {
            return Err(Error::Failed(
                "terminal applications are not supported yet".into(),
            ));
        }
        if entry.boolean("DBusActivatable") {
            match activate(connection, app_id, action, uris).await {
                Ok(()) => return Ok(()),
                Err(error) => eprintln!("Could not activate {app_id}, running it instead: {error}"),
            }
        }
        let locale = locale_of(&env);
        let command = entry
            .command(action, uris, locale.as_deref())
            .map_err(Error::Failed)?;
        let name = entry.name(locale.as_deref());
        start(
            &self.state,
            &env,
            app_id,
            &name,
            &entry,
            command,
            Kind::Launched,
        )
        .await
        .map_err(Error::Failed)
    }
}

/// The locale for translated names
pub(crate) fn locale_of(env: &Environment) -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env.get_str(name))
        .map(str::to_owned)
}

/// Runs a command for a desktop entry, in a scope of its own under systemd
pub(crate) async fn start(
    state: &State,
    env: &Environment,
    app_id: &str,
    name: &str,
    entry: &DesktopEntry,
    command: Vec<String>,
    kind: Kind,
) -> Result<(), String> {
    let systemd = state.systemd();
    // Under systemd the application waits until it is in its scope, so that
    // nothing it starts early ends up outside of it
    let gate = match &systemd {
        Some(_) => Some(pipe_with(PipeFlags::CLOEXEC).map_err(|e| e.to_string())?),
        None => None,
    };
    let mut process = match &gate {
        Some((reader, _)) => {
            let mut process = Command::new(&state.exe);
            process
                .arg(format!("--exec-after-fd={}", reader.as_raw_fd()))
                .arg("--")
                .args(&command);
            let fd = reader.as_raw_fd();
            // SAFETY: only async-signal-safe fcntl runs between fork and exec
            unsafe {
                process.pre_exec(move || {
                    fcntl_setfd(BorrowedFd::borrow_raw(fd), FdFlags::empty())
                        .map_err(io::Error::from)
                });
            }
            process
        }
        None => {
            let mut process = Command::new(&command[0]);
            process.args(&command[1..]);
            process
        }
    };
    process
        .env_clear()
        .envs(env.iter())
        .stdin(Stdio::null())
        .process_group(0);
    if let Some(dir) = entry.string("Path").filter(|dir| Path::new(dir).is_dir()) {
        process.current_dir(dir);
    }
    let child = process
        .spawn()
        .map_err(|error| format!("could not run {}: {error}", command[0]))?;
    let pid = child.id().unwrap_or(0);
    println!("Started {app_id} (pid {pid}): {}", command.join(" "));

    match (systemd, gate) {
        (Some(systemd), Some((reader, writer))) => {
            drop(reader);
            if let Err(error) = systemd
                .start_app_scope(app_id, name, pid, SCOPE_TIMEOUT)
                .await
            {
                eprintln!("{app_id} runs without a scope of its own: {error}");
            }
            // Lets the application run
            drop(writer);
            // Logging out stops the scope
            Groups::reap(app_id.to_owned(), child);
        }
        _ => state.groups.track(app_id.to_owned(), child, kind),
    }
    Ok(())
}

// For applications that are started through their D-Bus name
async fn activate(
    connection: &Connection,
    app_id: &str,
    action: Option<&str>,
    uris: &[String],
) -> zbus::Result<()> {
    let path = format!("/{}", app_id.replace('.', "/").replace('-', "_"));
    let proxy = zbus::Proxy::new(
        connection,
        app_id.to_owned(),
        path,
        "org.freedesktop.Application",
    )
    .await?;
    let platform_data: HashMap<&str, Value> = HashMap::new();
    match action {
        Some(action) => {
            let parameters: Vec<Value> = Vec::new();
            proxy
                .call_method("ActivateAction", &(action, parameters, platform_data))
                .await?
        }
        None if uris.is_empty() => proxy.call_method("Activate", &(platform_data,)).await?,
        None => proxy.call_method("Open", &(uris, platform_data)).await?,
    };
    Ok(())
}

/// Runs in the child for `--exec-after-fd`: waits until the session closes
/// the pipe, then becomes the application
pub(crate) fn exec_after_fd(fd: RawFd, command: &[OsString]) -> ExitCode {
    let Some((program, args)) = command.split_first() else {
        eprintln!("fluo-session: --exec-after-fd needs a command");
        return ExitCode::FAILURE;
    };
    if fd > 2 && rustix::io::fcntl_getfd(unsafe { BorrowedFd::borrow_raw(fd) }).is_ok() {
        // SAFETY: the session passed this descriptor for this purpose only
        let mut pipe = unsafe { File::from_raw_fd(fd) };
        let mut byte = [0];
        // Any outcome, end of file included, means go
        while let Err(error) = pipe.read(&mut byte) {
            if error.kind() != io::ErrorKind::Interrupted {
                break;
            }
        }
    }
    let error = std::process::Command::new(program).args(args).exec();
    eprintln!(
        "fluo-session: could not run {}: {error}",
        program.to_string_lossy()
    );
    ExitCode::from(127)
}
