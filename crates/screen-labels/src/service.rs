// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's side: who wants the labels.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard},
};

use async_channel::{Receiver, Sender};
use enumflags2::BitFlags;
use futures_util::StreamExt;
use zbus::{
    Connection, connection, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName, UniqueName},
};

use crate::{NAME, PATH, log, spawn};

struct Callers {
    names: BTreeSet<OwnedUniqueName>,
    sink: Box<dyn Fn(bool) + Send>,
}

impl Callers {
    /// Changes who wants the labels, and tells when that matters
    fn change(&mut self, change: impl FnOnce(&mut BTreeSet<OwnedUniqueName>)) {
        let before = !self.names.is_empty();
        change(&mut self.names);
        let wanted = !self.names.is_empty();
        if wanted != before {
            (self.sink)(wanted);
        }
    }
}

#[derive(Clone)]
struct Shared(Arc<Mutex<Callers>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Callers> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    fn add(&self, name: OwnedUniqueName) {
        self.lock().change(|names| {
            names.insert(name);
        });
    }

    fn remove(&self, name: &UniqueName<'_>) {
        self.lock()
            .change(|names| names.retain(|other| other.as_str() != name.as_str()));
    }
}

/// Serves the requests for labels until it is dropped
pub struct Service {
    _stop: Sender<()>,
}

impl Service {
    /// Serves on the session bus, which it connects to from another thread.
    ///
    /// `sink` is told whether the labels are wanted whenever that changes, from
    /// any thread. At first they are not.
    pub fn start(sink: impl Fn(bool) + Send + 'static) -> Service {
        let (service, callers, stopped) = Service::new(sink);
        spawn(move || {
            zbus::block_on(async {
                let serve = async { serve(connection::Builder::session()?, &callers).await };
                match serve.await {
                    Ok((connection, changes)) => run(connection, changes, callers, stopped).await,
                    Err(error) => log(format_args!("cannot serve: {error}")),
                }
            })
        });
        service
    }

    /// Serves on a bus of the caller's, and returns once it does
    pub fn start_on(
        bus: connection::Builder<'_>,
        sink: impl Fn(bool) + Send + 'static,
    ) -> zbus::Result<Service> {
        let (service, callers, stopped) = Service::new(sink);
        let (connection, changes) = zbus::block_on(serve(bus, &callers))?;
        spawn(move || zbus::block_on(run(connection, changes, callers, stopped)));
        Ok(service)
    }

    fn new(sink: impl Fn(bool) + Send + 'static) -> (Service, Shared, Receiver<()>) {
        let callers = Shared(Arc::new(Mutex::new(Callers {
            names: BTreeSet::new(),
            sink: Box::new(sink),
        })));
        let (stop, stopped) = async_channel::bounded(1);
        (Service { _stop: stop }, callers, stopped)
    }
}

/// Connects, exports the object and asks for the name. Also returns the names
/// that come and go on the bus.
async fn serve(
    bus: connection::Builder<'_>,
    callers: &Shared,
) -> zbus::Result<(Connection, fdo::NameOwnerChangedStream)> {
    let labels = ScreenLabels {
        callers: callers.clone(),
    };
    let connection = bus.serve_at(PATH, labels)?.build().await?;
    let changes = fdo::DBusProxy::new(&connection)
        .await?
        .receive_name_owner_changed()
        .await?;
    // Without flags, nobody can take the name from a running shell, and one that
    // replaces it, as on a reload, waits in line for the name
    connection
        .request_name_with_flags(NAME, BitFlags::empty())
        .await?;
    Ok((connection, changes))
}

async fn run(
    connection: Connection,
    mut changes: fdo::NameOwnerChangedStream,
    callers: Shared,
    stopped: Receiver<()>,
) {
    let follow = async {
        while let Some(signal) = changes.next().await {
            if let Ok(args) = signal.args()
                && let (BusName::Unique(name), None) = (args.name(), args.new_owner().as_ref())
            {
                callers.remove(name);
            }
        }
    };
    let stop = async {
        // Only ever closed
        let _ = stopped.recv().await;
    };
    futures_util::pin_mut!(follow, stop);
    futures_util::future::select(follow, stop).await;
    if let Err(error) = connection.close().await {
        log(format_args!("could not leave the bus: {error}"));
    }
}

struct ScreenLabels {
    callers: Shared,
}

fn sender(header: &Header<'_>) -> fdo::Result<OwnedUniqueName> {
    header
        .sender()
        .map(|name| name.to_owned().into())
        .ok_or_else(|| fdo::Error::Failed("the caller has no name".into()))
}

#[interface(name = "io.liri.Fluo.ScreenLabels")]
impl ScreenLabels {
    async fn show(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<()> {
        let caller = sender(&header)?;
        self.callers.add(caller.clone());
        // It may have left before this was served, when there was nothing of it
        // to drop
        let bus = fdo::DBusProxy::new(connection).await?;
        if let Ok(false) = bus.name_has_owner(BusName::from(caller.as_ref())).await {
            self.callers.remove(&caller);
        }
        Ok(())
    }

    async fn hide(&self, #[zbus(header)] header: Header<'_>) -> fdo::Result<()> {
        let caller = sender(&header)?;
        self.callers.remove(&caller);
        Ok(())
    }
}
