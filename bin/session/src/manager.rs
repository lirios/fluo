// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `io.liri.Fluo.SessionManager`. Owning its name also keeps a second session
//! off the bus.
//!
//! Before the session ends, it asks its clients: it says it is about to, and
//! waits a moment for each of them to answer.
//!
//! Applications can also hold back logging out and switching users, which the
//! shell shows to the user, who may go on anyway.

use std::{collections::HashSet, sync::Arc};

use tokio::sync::{mpsc, watch};
use zbus::{
    Connection, fdo, interface, message::Header, names::OwnedUniqueName,
    object_server::SignalEmitter,
};

use crate::{
    cookies::{self, Cookies, sender},
    session::Event,
};

pub(crate) const NAME: &str = "io.liri.Fluo.SessionManager";
pub(crate) const PATH: &str = "/io/liri/Fluo/SessionManager";
pub(crate) const INTERFACE: &str = "io.liri.Fluo.SessionManager";

// The states of `SessionStateChanged`, numbered as in the Inhibit portal
/// The session runs, as after a query end that was called off
pub(crate) const RUNNING: u32 = 1;
/// The session is about to end, and waits for the clients to answer
pub(crate) const QUERY_END: u32 = 2;
/// The session is ending
pub(crate) const ENDING: u32 = 3;

// What an inhibitor holds back, numbered as in the Inhibit portal
const LOGOUT: u32 = 1;
const USER_SWITCH: u32 = 2;

/// What an application holds back, and why
struct Inhibition {
    app_id: String,
    reason: String,
    flags: u32,
}

#[derive(Default)]
struct Registered {
    all: HashSet<OwnedUniqueName>,
    /// Those asked that have not answered
    pending: HashSet<OwnedUniqueName>,
    inhibitors: Cookies<Inhibition>,
}

/// The programs asked before the session ends
#[derive(Default)]
pub(crate) struct Clients(watch::Sender<Registered>);

impl Clients {
    fn register(&self, client: OwnedUniqueName) {
        self.0.send_modify(|clients| {
            clients.all.insert(client);
        });
    }

    fn answer(&self, client: &OwnedUniqueName) {
        self.0.send_modify(|clients| {
            clients.pending.remove(client);
        });
    }

    /// Returns whether it held anything back
    fn forget(&self, client: &OwnedUniqueName) -> bool {
        let mut inhibited = false;
        self.0.send_modify(|clients| {
            clients.all.remove(client);
            clients.pending.remove(client);
            inhibited = clients.inhibitors.remove_owner(client);
        });
        inhibited
    }

    fn inhibit(&self, owner: OwnedUniqueName, inhibition: Inhibition) -> u32 {
        let mut cookie = 0;
        self.0.send_modify(|clients| {
            cookie = clients.inhibitors.add(owner, inhibition);
        });
        cookie
    }

    fn uninhibit(&self, owner: &OwnedUniqueName, cookie: u32) -> bool {
        let mut removed = false;
        self.0.send_modify(|clients| {
            removed = clients.inhibitors.remove_own(owner, cookie);
        });
        removed
    }

    /// Whether an application is holding back logging out
    pub(crate) fn inhibits_logout(&self) -> bool {
        let clients = self.0.borrow();
        clients
            .inhibitors
            .values()
            .any(|inhibition| inhibition.flags & LOGOUT != 0)
    }

    fn inhibitors(&self) -> Vec<(String, String, u32)> {
        let clients = self.0.borrow();
        clients
            .inhibitors
            .values()
            .map(|held| (held.app_id.clone(), held.reason.clone(), held.flags))
            .collect()
    }

    /// Expects an answer from every client there is
    pub(crate) fn ask(&self) {
        self.0
            .send_modify(|clients| clients.pending = clients.all.clone());
    }

    /// Returns once no answer is expected
    pub(crate) async fn answered(&self) {
        let mut clients = self.0.subscribe();
        // The sender is `self`, so it cannot go away while waiting
        let _ = clients.wait_for(|clients| clients.pending.is_empty()).await;
    }
}

pub(crate) struct Manager {
    pub(crate) events: mpsc::UnboundedSender<Event>,
    pub(crate) clients: Arc<Clients>,
}

#[interface(name = "io.liri.Fluo.SessionManager")]
impl Manager {
    /// Ends the session, unless an application holds that back, in which case
    /// `LogoutBlocked` follows. The reply comes before the session goes away.
    async fn logout(&self) {
        let _ = self.events.send(Event::Logout);
    }

    /// Ends the session, whatever applications hold back
    async fn force_logout(&self) {
        let _ = self.events.send(Event::ForceLogout);
    }

    /// Holds back what `flags` say, 1 for logging out and 2 for switching
    /// users, until `Uninhibit` or the caller leaves the bus
    async fn inhibit(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        app_id: String,
        reason: String,
        flags: u32,
    ) -> fdo::Result<u32> {
        if flags == 0 || flags & !(LOGOUT | USER_SWITCH) != 0 {
            return Err(fdo::Error::InvalidArgs(format!("unknown flags {flags}")));
        }
        let inhibition = Inhibition {
            app_id,
            reason,
            flags,
        };
        let owner = sender(&header)?;
        let cookie = self.clients.inhibit(owner.clone(), inhibition);
        if cookies::has_left(connection, &owner).await {
            self.clients.forget(&owner);
        }
        Self::inhibitors_changed(&emitter).await?;
        Ok(cookie)
    }

    async fn uninhibit(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        cookie: u32,
    ) -> fdo::Result<()> {
        if self.clients.uninhibit(&sender(&header)?, cookie) {
            Self::inhibitors_changed(&emitter).await?;
        }
        Ok(())
    }

    /// Who holds back what, as application ID, reason and flags
    async fn list_inhibitors(&self) -> Vec<(String, String, u32)> {
        self.clients.inhibitors()
    }

    /// Has the caller asked before the session ends, until it leaves the bus
    async fn register_client(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.clients.register(sender(&header)?);
        Ok(())
    }

    /// The caller is done, and the session may end as far as it is concerned
    async fn query_end_response(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        self.clients.answer(&sender(&header)?);
        Ok(())
    }

    #[zbus(signal)]
    async fn session_state_changed(emitter: &SignalEmitter<'_>, state: u32) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn inhibitors_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    /// `Logout` was called off because of an inhibitor
    #[zbus(signal)]
    async fn logout_blocked(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Emits `LogoutBlocked`
pub(crate) async fn announce_blocked(connection: &Connection) {
    let emitted = async {
        let emitter = SignalEmitter::new(connection, PATH)?;
        Manager::logout_blocked(&emitter).await
    };
    if let Err(error) = emitted.await {
        eprintln!("Could not emit LogoutBlocked: {error}");
    }
}

/// Emits `SessionStateChanged`
pub(crate) async fn announce(connection: &Connection, state: u32) {
    let emitted = async {
        let emitter = SignalEmitter::new(connection, PATH)?;
        Manager::session_state_changed(&emitter, state).await
    };
    if let Err(error) = emitted.await {
        eprintln!("Could not emit SessionStateChanged: {error}");
    }
}

/// Forgets the clients that leave the bus, and what they held back
pub(crate) async fn forget_when_gone(connection: Connection, clients: Arc<Clients>) {
    let bus = connection.clone();
    cookies::on_leaving(bus, async move |name| {
        if !clients.forget(&name.to_owned().into()) {
            return;
        }
        let emitted = async {
            let emitter = SignalEmitter::new(&connection, PATH)?;
            Manager::inhibitors_changed(&emitter).await
        };
        if let Err(error) = emitted.await {
            eprintln!("Could not emit InhibitorsChanged: {error}");
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use zbus::names::UniqueName;

    use super::*;

    fn client(name: &str) -> OwnedUniqueName {
        UniqueName::try_from(name).unwrap().into()
    }

    fn pending(clients: &Clients) -> usize {
        clients.0.borrow().pending.len()
    }

    #[tokio::test]
    async fn waits_for_every_client_to_answer_or_leave() {
        let clients = Clients::default();
        clients.ask();
        clients.answered().await;

        clients.register(client(":1.1"));
        clients.register(client(":1.2"));
        clients.ask();
        // Too late to be asked
        clients.register(client(":1.3"));
        assert_eq!(pending(&clients), 2);
        clients.answer(&client(":1.1"));
        clients.forget(&client(":1.2"));
        clients.answered().await;
    }

    #[test]
    fn only_logout_inhibitors_hold_back_logging_out() {
        let clients = Clients::default();
        let held = |flags| Inhibition {
            app_id: "org.example.App".into(),
            reason: "Saving".into(),
            flags,
        };
        clients.inhibit(client(":1.1"), held(USER_SWITCH));
        assert!(!clients.inhibits_logout());
        let cookie = clients.inhibit(client(":1.2"), held(LOGOUT | USER_SWITCH));
        assert!(clients.inhibits_logout());
        assert!(!clients.uninhibit(&client(":1.1"), cookie), "not its own");
        assert!(clients.forget(&client(":1.2")));
        assert!(!clients.inhibits_logout());
        assert_eq!(clients.inhibitors().len(), 1);
    }
}
