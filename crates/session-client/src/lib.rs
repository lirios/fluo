// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's side of the session: logging out and starting applications
//! through fluo-session, telling who holds back logging out or sleep, and
//! following the login session in logind, for locking.
//!
//! [`Service`] does it from a thread of its own, so that a slow daemon never
//! stalls the user interface, and hands what happened to a callback that runs
//! on that thread.
//!
//! The logind part follows the login session named by `XDG_SESSION_ID`. A
//! nested session has none, and then nothing comes from logind.

mod proxies;
mod service;

pub use fluo_logind::Blocker;
pub use proxies::{LauncherProxy, SessionManagerProxy};
pub use service::{Event, Service};
