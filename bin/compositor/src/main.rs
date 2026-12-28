// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod backlight;
mod cursor;
mod edid;
mod handlers;
mod idle;
mod input;
mod keybindings;
mod logind;
mod outputs;
mod peripherals;
mod power;
mod ready;
mod render;
mod runtime;
mod setups;
mod shell;
mod state;
#[cfg(test)]
mod tests;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    // Before anything can start a child that would inherit the pipe
    let ready = ready::Ready::from_env();
    let result = backend::parse(std::env::args_os().skip(1), |name| std::env::var_os(name))
        .map_err(Into::into)
        .and_then(|options| backend::run(options, ready));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fluo-compositor: {error}");
            ExitCode::FAILURE
        }
    }
}
