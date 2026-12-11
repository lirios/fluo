// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod handlers;
mod input;
mod ready;
mod render;
mod runtime;
mod shell;
mod state;
#[cfg(test)]
mod tests;
mod window;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Before anything can start a child that would inherit the pipe
    let ready = ready::Ready::from_env();
    backend::run(ready)
}
