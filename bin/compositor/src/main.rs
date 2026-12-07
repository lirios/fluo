// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod handlers;
mod input;
mod render;
mod runtime;
mod shell;
mod state;
#[cfg(test)]
mod tests;
mod window;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    backend::run()
}
