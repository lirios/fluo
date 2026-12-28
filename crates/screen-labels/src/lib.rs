// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The names of the screens that the shell shows on them, while a program such
//! as the Displays settings asks for it, over a private D-Bus service on the
//! session bus. See docs/architecture/outputs.md.
//!
//! The shell serves it with [`Service`], and a program asks with [`Request`].
//! The labels are for as long as someone wants them: a program that leaves the
//! bus does not want them anymore.

mod request;
mod service;

pub use request::Request;
pub use service::Service;

/// The bus name of the shell's service, which is also its interface
pub const NAME: &str = "io.liri.Fluo.ScreenLabels";
pub const PATH: &str = "/io/liri/Fluo/ScreenLabels";

#[zbus::proxy(
    interface = "io.liri.Fluo.ScreenLabels",
    default_service = "io.liri.Fluo.ScreenLabels",
    default_path = "/io/liri/Fluo/ScreenLabels",
    gen_blocking = false
)]
pub trait ScreenLabels {
    /// Shows the labels until the caller hides them, or leaves the bus
    fn show(&self) -> zbus::Result<()>;

    /// The caller does not need the labels anymore
    fn hide(&self) -> zbus::Result<()>;
}

fn log(message: impl std::fmt::Display) {
    eprintln!("fluo-screen-labels: {message}");
}

fn spawn(body: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("fluo-labels".into())
        .spawn(body);
    if let Err(error) = spawned {
        log(format_args!("cannot start a thread: {error}"));
    }
}
