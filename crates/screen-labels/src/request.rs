// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The side of the program that wants the labels.

use async_channel::{Receiver, Sender};
use futures_util::{StreamExt, future::Either};
use zbus::{connection, fdo, names::BusName, proxy::CacheProperties};

use crate::{NAME, ScreenLabelsProxy, log, spawn};

/// Asks the shell to show the names of the screens on them, until it is
/// dropped. Without a shell nothing happens, and one that comes later is asked
/// too.
pub struct Request {
    active: Sender<bool>,
}

impl Request {
    /// Asks on the session bus. The labels are not wanted yet, and it connects
    /// the first time that they are.
    pub fn start() -> Request {
        Request::spawn(connection::Builder::session)
    }

    /// Asks on the bus at `address`
    pub fn start_on(address: &str) -> Request {
        let address = address.to_owned();
        Request::spawn(move || connection::Builder::address(address.as_str()))
    }

    fn spawn(
        bus: impl FnOnce() -> zbus::Result<connection::Builder<'static>> + Send + 'static,
    ) -> Request {
        let (active, changes) = async_channel::unbounded();
        spawn(move || {
            zbus::block_on(async {
                // Closed when it is dropped
                while let Ok(active) = changes.recv().await {
                    if active {
                        if let Err(error) = ask(bus, &changes).await {
                            log(format_args!("cannot ask for the labels: {error}"));
                        }
                        break;
                    }
                }
            })
        });
        Request { active }
    }

    /// Whether the labels are wanted. It does not wait for the shell.
    pub fn set_active(&self, active: bool) {
        // Only fails when there is no bus
        let _ = self.active.try_send(active);
    }
}

/// Goes on until the request is dropped, starting with the labels wanted
async fn ask(
    bus: impl FnOnce() -> zbus::Result<connection::Builder<'static>>,
    changes: &Receiver<bool>,
) -> zbus::Result<()> {
    let connection = bus()?.build().await?;
    let dbus = fdo::DBusProxy::new(&connection).await?;
    // Followed before asking for the owner, so that no change is missed
    let mut owners = dbus
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    let mut served = dbus.name_has_owner(BusName::try_from(NAME)?).await?;
    let labels = ScreenLabelsProxy::builder(&connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await?;

    let mut wanted = true;
    // What this shell was told last, if anything
    let mut told = None;
    loop {
        // What changed during the last call: only the latest matters
        while let Ok(active) = changes.try_recv() {
            wanted = active;
        }
        if served && told != Some(wanted) {
            // One call at a time, as the shell may serve two in any order
            let answer = if wanted {
                labels.show().await
            } else {
                labels.hide().await
            };
            if let Err(error) = answer {
                log(format_args!("the shell did not take the request: {error}"));
            }
            told = Some(wanted);
            continue;
        }
        let changed = std::pin::pin!(changes.recv());
        match futures_util::future::select(changed, owners.next()).await {
            Either::Left((Ok(active), _)) => wanted = active,
            Either::Right((Some(signal), _)) => {
                served = signal.args()?.new_owner().is_some();
                told = None;
            }
            // Dropped, or the bus is gone
            _ => break,
        }
    }
    // Which also tells the shell that the labels are not wanted
    drop((labels, owners, dbus));
    connection.close().await
}
