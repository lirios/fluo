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
    /// Ends the session, unless an application holds that back; the reply
    /// comes before the session goes away
    fn logout(&self) -> zbus::Result<()>;
    /// Ends the session whatever applications hold back
    fn force_logout(&self) -> zbus::Result<()>;
    /// Who holds back what, as application ID, reason and flags: 1 for
    /// logging out, 2 for switching users
    fn list_inhibitors(&self) -> zbus::Result<Vec<(String, String, u32)>>;
    #[zbus(signal)]
    fn inhibitors_changed(&self) -> zbus::Result<()>;
    /// A logout was called off because of an inhibitor
    #[zbus(signal)]
    fn logout_blocked(&self) -> zbus::Result<()>;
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
