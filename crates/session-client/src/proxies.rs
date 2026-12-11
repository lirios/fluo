// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What fluo-session serves on the session bus.

use zbus::proxy;

/// `io.liri.Fluo.SessionManager`
#[proxy(
    interface = "io.liri.Fluo.SessionManager",
    default_service = "io.liri.Fluo.SessionManager",
    default_path = "/io/liri/Fluo/SessionManager"
)]
pub trait SessionManager {
    /// Ends the session; the reply comes before the session goes away
    fn logout(&self) -> zbus::Result<()>;
}

/// `io.liri.Fluo.Launcher`
#[proxy(
    interface = "io.liri.Fluo.Launcher",
    default_service = "io.liri.Fluo.Launcher",
    default_path = "/io/liri/Fluo/Launcher"
)]
pub trait Launcher {
    /// `app_id` is a desktop file ID, with or without `.desktop`
    fn launch_application(&self, app_id: &str, uris: &[&str]) -> zbus::Result<()>;
    fn launch_action(&self, app_id: &str, action: &str) -> zbus::Result<()>;
}
