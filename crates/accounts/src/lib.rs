// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The user accounts of the system, from the `org.freedesktop.Accounts`
//! service (AccountsService), for the shell.
//!
//! [`Service`] follows the daemon on the system bus from a thread of its own,
//! so that a slow or missing daemon, or a polkit prompt, never stalls the user
//! interface. It reports what it learns as [`Event`]s to a callback that runs
//! on that thread, and takes requests that report failures the same way. A
//! missing daemon is not an error: it is reported as unavailable.

mod hash;
mod props;
mod proxies;
mod service;
mod user;

pub use hash::hash_password;
pub use props::{ExpirationPolicy, LoginEntry, UserProps};
pub use service::{Event, Failure, Found, Request, Service, UserCall};
pub use user::find_user;
