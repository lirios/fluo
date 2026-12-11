// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `io.liri.Fluo.SessionManager`. Owning its name also keeps a second session
//! off the bus.

use tokio::sync::mpsc;
use zbus::interface;

use crate::session::Event;

pub(crate) const NAME: &str = "io.liri.Fluo.SessionManager";
pub(crate) const PATH: &str = "/io/liri/Fluo/SessionManager";
pub(crate) const INTERFACE: &str = "io.liri.Fluo.SessionManager";

pub(crate) struct Manager {
    pub(crate) events: mpsc::UnboundedSender<Event>,
}

#[interface(name = "io.liri.Fluo.SessionManager")]
impl Manager {
    /// Ends the session; the reply comes before the session goes away
    async fn logout(&self) {
        let _ = self.events.send(Event::Logout);
    }
}
