// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.ScreenSaver`, as a thin layer over logind.
//!
//! Locking asks logind, which tells the shell. Whether the screen is locked is
//! the session's LockedHint, which the shell sets.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use fluo_logind::{Inhibitor, ManagerProxy, Mode, SessionProxy, What, idle_time, inhibit};
use futures_util::StreamExt;
use zbus::{
    Connection, fdo, interface,
    message::Header,
    names::{BusName, OwnedUniqueName, UniqueName, WellKnownName},
    object_server::SignalEmitter,
};

use crate::logind::Logind;

pub(crate) const NAME: &str = "org.freedesktop.ScreenSaver";
// Applications use either one
pub(crate) const PATHS: [&str; 2] = ["/ScreenSaver", "/org/freedesktop/ScreenSaver"];

struct Cookie {
    owner: OwnedUniqueName,
    // Released when the cookie is dropped
    _inhibitor: Option<Inhibitor>,
}

#[derive(Default)]
struct Cookies {
    next: u32,
    active: HashMap<u32, Cookie>,
}

impl Cookies {
    fn add(&mut self, owner: OwnedUniqueName, inhibitor: Option<Inhibitor>) -> u32 {
        // Zero is never handed out
        self.next = self.next.wrapping_add(1).max(1);
        while self.active.contains_key(&self.next) {
            self.next = self.next.wrapping_add(1).max(1);
        }
        self.active.insert(
            self.next,
            Cookie {
                owner,
                _inhibitor: inhibitor,
            },
        );
        self.next
    }

    fn remove(&mut self, cookie: u32) -> bool {
        self.active.remove(&cookie).is_some()
    }

    fn remove_owner(&mut self, owner: &UniqueName<'_>) {
        self.active
            .retain(|_, cookie| cookie.owner.as_ref() != *owner);
    }
}

struct State {
    session: Option<SessionProxy<'static>>,
    manager: Option<ManagerProxy<'static>>,
    locked_since: Mutex<Option<Instant>>,
    cookies: Mutex<Cookies>,
}

impl State {
    fn locked_since(&self) -> MutexGuard<'_, Option<Instant>> {
        self.locked_since.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn cookies(&self) -> MutexGuard<'_, Cookies> {
        self.cookies.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(crate) struct ScreenSaver {
    state: Arc<State>,
}

#[interface(name = "org.freedesktop.ScreenSaver")]
impl ScreenSaver {
    async fn lock(&self) {
        match &self.state.session {
            Some(session) => {
                if let Err(error) = session.lock().await {
                    eprintln!("Could not lock the session: {error}");
                }
            }
            None => eprintln!("Cannot lock: Fluo runs without a login session"),
        }
    }

    async fn set_active(&self, active: bool) -> bool {
        // Turning the screen saver off means unlocking, which only the user can do
        if !active || self.state.session.is_none() {
            return false;
        }
        self.lock().await;
        true
    }

    async fn get_active(&self) -> bool {
        self.state.locked_since().is_some()
    }

    async fn get_active_time(&self) -> u32 {
        let since = *self.state.locked_since();
        since.map_or(0, |since| since.elapsed().as_secs() as u32)
    }

    async fn get_session_idle_time(&self) -> u32 {
        let Some(session) = &self.state.session else {
            return 0;
        };
        idle_time(session).await.as_secs() as u32
    }

    /// Needs idle support in the compositor
    async fn simulate_user_activity(&self) {}

    async fn inhibit(
        &self,
        #[zbus(header)] header: Header<'_>,
        application_name: &str,
        reason_for_inhibit: &str,
    ) -> fdo::Result<u32> {
        let owner = header
            .sender()
            .ok_or_else(|| fdo::Error::Failed("the caller has no name".into()))?
            .to_owned()
            .into();
        let inhibitor = match &self.state.manager {
            Some(manager) => Some(
                inhibit(
                    manager,
                    What::IDLE,
                    application_name,
                    reason_for_inhibit,
                    Mode::Block,
                )
                .await
                .map_err(|error| fdo::Error::Failed(error.to_string()))?,
            ),
            None => None,
        };
        Ok(self.state.cookies().add(owner, inhibitor))
    }

    async fn un_inhibit(&self, cookie: u32) {
        self.state.cookies().remove(cookie);
    }

    async fn throttle(&self, _application_name: &str, _reason_for_inhibit: &str) -> u32 {
        0
    }

    async fn un_throttle(&self, _cookie: u32) {}

    #[zbus(signal)]
    async fn active_changed(emitter: &SignalEmitter<'_>, active: bool) -> zbus::Result<()>;
}

/// Serves the interface and follows logind for it
pub(crate) async fn serve(connection: &Connection, logind: Option<&Logind>) -> zbus::Result<()> {
    let state = Arc::new(State {
        session: logind.map(|logind| logind.login.session.clone()),
        manager: logind.map(|logind| logind.login.manager.clone()),
        locked_since: Mutex::new(None),
        cookies: Mutex::default(),
    });
    for path in PATHS {
        let screensaver = ScreenSaver {
            state: state.clone(),
        };
        connection.object_server().at(path, screensaver).await?;
    }
    if let Some(session) = &state.session {
        if session.locked_hint().await.unwrap_or(false) {
            *state.locked_since() = Some(Instant::now());
        }
        tokio::spawn(follow_locked_hint(
            connection.clone(),
            session.clone(),
            state.clone(),
        ));
    }
    tokio::spawn(release_when_gone(connection.clone(), state));

    let name = WellKnownName::try_from(NAME)?;
    let flags = zbus::fdo::RequestNameFlags::DoNotQueue.into();
    match connection.request_name_with_flags(name, flags).await {
        Ok(zbus::fdo::RequestNameReply::PrimaryOwner) => {}
        Ok(_) | Err(_) => eprintln!("{NAME} is owned by another program, not providing it"),
    }
    Ok(())
}

async fn follow_locked_hint(
    connection: Connection,
    session: SessionProxy<'static>,
    state: Arc<State>,
) {
    let mut changes = session.receive_locked_hint_changed().await;
    while let Some(change) = changes.next().await {
        let Ok(locked) = change.get().await else {
            continue;
        };
        {
            let mut since = state.locked_since();
            if since.is_some() == locked {
                continue;
            }
            *since = locked.then(Instant::now);
        }
        for path in PATHS {
            let Ok(iface) = connection
                .object_server()
                .interface::<_, ScreenSaver>(path)
                .await
            else {
                continue;
            };
            if let Err(error) = ScreenSaver::active_changed(iface.signal_emitter(), locked).await {
                eprintln!("Could not emit ActiveChanged: {error}");
            }
        }
    }
}

// Inhibitors of programs that quit or crash without releasing them
async fn release_when_gone(connection: Connection, state: Arc<State>) {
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
            state.cookies().remove_owner(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owner(name: &str) -> OwnedUniqueName {
        UniqueName::try_from(name).unwrap().into()
    }

    #[test]
    fn cookies_are_never_zero_and_never_reused_while_held() {
        let mut cookies = Cookies {
            next: u32::MAX - 1,
            ..Default::default()
        };
        let a = cookies.add(owner(":1.1"), None);
        let b = cookies.add(owner(":1.1"), None);
        assert_eq!(a, u32::MAX);
        assert_eq!(b, 1);
        cookies.next = 0;
        assert_eq!(cookies.add(owner(":1.2"), None), 2);
    }

    #[test]
    fn releases_cookies_by_cookie_and_by_owner() {
        let mut cookies = Cookies::default();
        let a = cookies.add(owner(":1.1"), None);
        let b = cookies.add(owner(":1.2"), None);
        let c = cookies.add(owner(":1.2"), None);
        assert!(cookies.remove(a));
        assert!(!cookies.remove(a));
        cookies.remove_owner(&UniqueName::try_from(":1.2").unwrap());
        assert!(!cookies.remove(b));
        assert!(!cookies.remove(c));
        assert!(cookies.active.is_empty());
    }
}
