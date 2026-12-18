// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The login screen: `fluo-session --greeter`, which greetd runs.
//!
//! Nobody is logged in, so there is no session: no bus names, no systemd and
//! no autostart. Only the compositor runs, with the environment that the
//! compositor of a session would have.

use std::{
    ffi::OsString,
    process::{ExitCode, ExitStatus},
};

use tokio::sync::mpsc;

use crate::{
    compositor,
    environment::Environment,
    launcher,
    locale::Locale,
    session::{STOP_TIMEOUT, Signals, exit_code, fail},
    sessions,
};

/// The session program that the greeter asks greetd to start for Fluo
const SESSION: &str = "FLUO_GREETER_SESSION";

/// The sessions the greeter offers, as JSON
const SESSIONS: &str = "FLUO_GREETER_SESSIONS";

/// Runs the compositor as a greeter, and ends when it does
pub(crate) async fn run(mut env: Environment, compositor_args: Vec<OsString>) -> ExitCode {
    println!("Fluo greeter {}", env!("CARGO_PKG_VERSION"));
    // There is nothing to publish changes to, so they are not followed
    let (locale_tx, _) = mpsc::unbounded_channel();
    Locale::load(locale_tx).await.apply(&mut env);
    // greetd runs this to start the session, with a PATH that may not have the
    // prefix Fluo is installed in
    if env.get_str(SESSION).is_none() {
        match std::env::current_exe() {
            Ok(exe) => env.set(SESSION, exe),
            Err(error) => eprintln!("Leaving {SESSION} to PATH: {error}"),
        }
    }
    if env.get_str(SESSIONS).is_none() {
        let fluo = env.get_str(SESSION).unwrap_or("fluo-session");
        let list = sessions::list(&env, fluo, launcher::locale_of(&env).as_deref());
        env.set(SESSIONS, sessions::to_json(&list));
    }

    let mut signals = match Signals::new() {
        Ok(signals) => signals,
        Err(error) => return fail(format!("could not watch signals: {error}")),
    };
    let mut args = vec![OsString::from("--greeter")];
    args.extend(compositor_args);
    // What the compositor says about its display is for a session
    let (mut compositor, _vars) = match compositor::spawn(&env, &args) {
        Ok(compositor) => compositor,
        Err(error) => return fail(error),
    };

    let status: Option<std::io::Result<ExitStatus>> = tokio::select! {
        status = compositor.wait() => Some(status),
        _ = signals.recv() => None,
    };
    // Whatever the compositor left behind, too
    compositor.terminate(STOP_TIMEOUT).await;

    match status {
        None => ExitCode::SUCCESS,
        // The compositor exits with status 0 once the user has logged in
        Some(Ok(status)) => exit_code(status),
        Some(Err(error)) => fail(format!("could not wait for the compositor: {error}")),
    }
}
