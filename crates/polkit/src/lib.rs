// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asking polkit whether the program may do something that needs
//! authorization, such as managing the user accounts.
//!
//! [`Permission`] is what a settings page shows as a lock: it knows whether the
//! program is authorized for one action, asks the user to authenticate when
//! told to, and notices when the authorization is gone. It talks to polkit from
//! a thread of its own, because authenticating waits for the user, and reports
//! what it learns as [`Event`]s to a callback that runs on that thread.
//! Authenticating needs a polkit agent in the session, and its absence is
//! reported, not a reason to stop.

mod permission;

pub use permission::{Event, Permission};
