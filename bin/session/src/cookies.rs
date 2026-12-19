// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What programs hold until they give it back with a cookie, or leave the bus.

use std::collections::BTreeMap;

use futures_util::StreamExt;
use zbus::{
    Connection, fdo,
    message::Header,
    names::{BusName, OwnedUniqueName, UniqueName},
};

/// The program that made a call
pub(crate) fn sender(header: &Header<'_>) -> fdo::Result<OwnedUniqueName> {
    header
        .sender()
        .map(|name| name.to_owned().into())
        .ok_or_else(|| fdo::Error::Failed("the caller has no name".into()))
}

/// Whether `owner` is gone from the bus. A call may be served after its caller
/// left, when [`on_leaving`] found nothing of it to drop: ask after storing.
pub(crate) async fn has_left(connection: &Connection, owner: &UniqueName<'_>) -> bool {
    let asked = async {
        let bus = fdo::DBusProxy::new(connection).await?;
        bus.name_has_owner(BusName::from(owner.as_ref())).await
    };
    matches!(asked.await, Ok(false))
}

pub(crate) struct Cookies<T> {
    next: u32,
    held: BTreeMap<u32, (OwnedUniqueName, T)>,
}

impl<T> Default for Cookies<T> {
    fn default() -> Self {
        Self {
            next: 0,
            held: BTreeMap::new(),
        }
    }
}

impl<T> Cookies<T> {
    pub(crate) fn add(&mut self, owner: OwnedUniqueName, value: T) -> u32 {
        // Zero is never handed out
        self.next = self.next.wrapping_add(1).max(1);
        while self.held.contains_key(&self.next) {
            self.next = self.next.wrapping_add(1).max(1);
        }
        self.held.insert(self.next, (owner, value));
        self.next
    }

    /// Drops what the cookie holds, whoever asks
    pub(crate) fn remove(&mut self, cookie: u32) -> bool {
        self.held.remove(&cookie).is_some()
    }

    /// Drops what the cookie holds, if it is `owner`'s
    pub(crate) fn remove_own(&mut self, owner: &UniqueName<'_>, cookie: u32) -> bool {
        let own = self
            .held
            .get(&cookie)
            .is_some_and(|(holder, _)| holder.as_str() == owner.as_str());
        own && self.remove(cookie)
    }

    /// Drops what `owner` holds, and returns whether there was anything
    pub(crate) fn remove_owner(&mut self, owner: &UniqueName<'_>) -> bool {
        let before = self.held.len();
        self.held
            .retain(|_, (holder, _)| holder.as_str() != owner.as_str());
        self.held.len() != before
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &T> {
        self.held.values().map(|(_, value)| value)
    }
}

/// Calls `gone` with every program that leaves the bus
pub(crate) async fn on_leaving(connection: Connection, mut gone: impl AsyncFnMut(&UniqueName<'_>)) {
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
            gone(name).await;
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
        let a = cookies.add(owner(":1.1"), ());
        let b = cookies.add(owner(":1.1"), ());
        assert_eq!(a, u32::MAX);
        assert_eq!(b, 1);
        cookies.next = 0;
        assert_eq!(cookies.add(owner(":1.2"), ()), 2);
    }

    #[test]
    fn releases_cookies_by_cookie_and_by_owner() {
        let mut cookies = Cookies::default();
        let a = cookies.add(owner(":1.1"), ());
        let b = cookies.add(owner(":1.2"), ());
        let c = cookies.add(owner(":1.2"), ());
        let other = UniqueName::try_from(":1.2").unwrap();
        assert!(!cookies.remove_own(&other, a), "it is another's");
        assert!(cookies.remove(a));
        assert!(!cookies.remove(a));
        assert!(cookies.remove_owner(&other));
        assert!(!cookies.remove_owner(&other));
        assert!(!cookies.remove(b));
        assert!(!cookies.remove(c));
        assert!(cookies.is_empty());
    }
}
