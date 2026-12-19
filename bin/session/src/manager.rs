// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `io.liri.Fluo.SessionManager`. Owning its name also keeps a second session
//! off the bus.
//!
//! Before the session ends, it asks its clients: it says it is about to, and
//! waits a moment for each of them to answer.

use std::{collections::HashSet, sync::Arc};

use futures_util::StreamExt;
use tokio::sync::{mpsc, watch};
use zbus::{
    Connection, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName},
    object_server::SignalEmitter,
};

use crate::session::Event;

pub(crate) const NAME: &str = "io.liri.Fluo.SessionManager";
pub(crate) const PATH: &str = "/io/liri/Fluo/SessionManager";
pub(crate) const INTERFACE: &str = "io.liri.Fluo.SessionManager";

// The states of `SessionStateChanged`, numbered as in the Inhibit portal
/// The session is about to end, and waits for the clients to answer
pub(crate) const QUERY_END: u32 = 2;
/// The session is ending
pub(crate) const ENDING: u32 = 3;

#[derive(Default)]
struct Registered {
    all: HashSet<OwnedUniqueName>,
    /// Those asked that have not answered
    pending: HashSet<OwnedUniqueName>,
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

    fn forget(&self, client: &OwnedUniqueName) {
        self.0.send_modify(|clients| {
            clients.all.remove(client);
            clients.pending.remove(client);
        });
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

fn sender(header: &Header<'_>) -> fdo::Result<OwnedUniqueName> {
    header
        .sender()
        .map(|name| name.to_owned().into())
        .ok_or_else(|| fdo::Error::Failed("the caller has no name".into()))
}

#[interface(name = "io.liri.Fluo.SessionManager")]
impl Manager {
    /// Ends the session; the reply comes before the session goes away
    async fn logout(&self) {
        let _ = self.events.send(Event::Logout);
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

/// Forgets the clients that leave the bus
pub(crate) async fn forget_when_gone(connection: Connection, clients: Arc<Clients>) {
    let changes = async {
        fdo::DBusProxy::new(&connection)
            .await?
            .receive_name_owner_changed()
            .await
    };
    let mut changes = match changes.await {
        Ok(changes) => changes,
        Err(error) => {
            eprintln!("Could not watch for programs leaving the bus: {error}");
            return;
        }
    };
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else {
            continue;
        };
        if let (BusName::Unique(name), None) = (args.name(), args.new_owner().as_ref()) {
            clients.forget(&name.to_owned().into());
        }
    }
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
}
