// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod backend;
mod handlers;
mod input;
mod runtime;
mod shell;
mod state;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    backend::run()
}
