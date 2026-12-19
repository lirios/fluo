// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.PowerManagement.Inhibit`, which some applications use to
//! keep the system from suspending, as a thin layer over logind.

use std::sync::{Arc, Mutex, MutexGuard};

use fluo_logind::{Inhibitor, ManagerProxy, What, inhibit_weakly};
use zbus::{
    Connection, fdo, interface, message::Header, names::WellKnownName, object_server::SignalEmitter,
};

use crate::{
    cookies::{self, Cookies},
    logind::Logind,
};

/// Applications call either of these
const NAMES: [&str; 2] = [
    "org.freedesktop.PowerManagement",
    "org.freedesktop.PowerManagement.Inhibit",
];
const PATH: &str = "/org/freedesktop/PowerManagement/Inhibit";
pub(crate) const INTERFACE: &str = "org.freedesktop.PowerManagement.Inhibit";

/// The locks, released when their cookie goes
type Locks = Arc<Mutex<Cookies<Option<Inhibitor>>>>;

fn lock(locks: &Locks) -> MutexGuard<'_, Cookies<Option<Inhibitor>>> {
    locks.lock().unwrap_or_else(|e| e.into_inner())
}

struct PowerManagement {
    manager: Option<ManagerProxy<'static>>,
    locks: Locks,
}

#[interface(name = "org.freedesktop.PowerManagement.Inhibit")]
impl PowerManagement {
    async fn inhibit(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] connection: &Connection,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        application: &str,
        reason: &str,
    ) -> fdo::Result<u32> {
        let owner = cookies::sender(&header)?;
        let inhibitor = match &self.manager {
            Some(manager) => Some(
                inhibit_weakly(manager, What::SLEEP, application, reason)
                    .await
                    .map_err(|error| fdo::Error::Failed(error.to_string()))?,
            ),
            None => None,
        };
        let (cookie, first) = {
            let mut locks = lock(&self.locks);
            let first = locks.is_empty();
            (locks.add(owner.clone(), inhibitor), first)
        };
        if first {
            Self::has_inhibit_changed(&emitter, true).await?;
        }
        if cookies::has_left(connection, &owner).await {
            let last = {
                let mut locks = lock(&self.locks);
                locks.remove(cookie) && locks.is_empty()
            };
            if last {
                Self::has_inhibit_changed(&emitter, false).await?;
            }
        }
        Ok(cookie)
    }

    async fn un_inhibit(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        cookie: u32,
    ) -> fdo::Result<()> {
        let last = {
            let mut locks = lock(&self.locks);
            locks.remove(cookie) && locks.is_empty()
        };
        if last {
            Self::has_inhibit_changed(&emitter, false).await?;
        }
        Ok(())
    }

    async fn has_inhibit(&self) -> bool {
        !lock(&self.locks).is_empty()
    }

    #[zbus(signal)]
    async fn has_inhibit_changed(
        emitter: &SignalEmitter<'_>,
        has_inhibit: bool,
    ) -> zbus::Result<()>;
}

/// Serves the interface, and owns its names if no one else does
pub(crate) async fn serve(connection: &Connection, logind: Option<&Logind>) -> zbus::Result<()> {
    let locks = Locks::default();
    let interface = PowerManagement {
        manager: logind.map(|logind| logind.login.manager.clone()),
        locks: locks.clone(),
    };
    connection.object_server().at(PATH, interface).await?;

    let bus = connection.clone();
    tokio::spawn(cookies::on_leaving(connection.clone(), async move |name| {
        let last = {
            let mut locks = lock(&locks);
            locks.remove_owner(name) && locks.is_empty()
        };
        if !last {
            return;
        }
        let emitted = async {
            let emitter = SignalEmitter::new(&bus, PATH)?;
            PowerManagement::has_inhibit_changed(&emitter, false).await
        };
        if let Err(error) = emitted.await {
            eprintln!("Could not emit HasInhibitChanged: {error}");
        }
    }));

    for name in NAMES {
        let well_known = WellKnownName::try_from(name)?;
        let flags = fdo::RequestNameFlags::DoNotQueue.into();
        match connection.request_name_with_flags(well_known, flags).await {
            Ok(fdo::RequestNameReply::PrimaryOwner) => {}
            Ok(_) | Err(_) => eprintln!("{name} is owned by another program, not providing it"),
        }
    }
    Ok(())
}
