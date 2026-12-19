// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the inhibitor locks of others hold back.

use futures_util::StreamExt;
use zbus::fdo::PropertiesProxy;

use crate::{ManagerProxy, What};

/// Who holds back sleep, and why
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocker {
    pub who: String,
    pub why: String,
}

/// What `block` and `block-weak` locks hold back now
pub async fn blocked(manager: &ManagerProxy<'_>) -> What {
    let block = manager.block_inhibited().await.unwrap_or_default();
    // Not there before systemd 257
    let weak = manager.block_weak_inhibited().await.unwrap_or_default();
    What::parse(&block) | What::parse(&weak)
}

/// Reports [`blocked`], and then again each time it changes, until `report`
/// returns false or the bus connection closes
///
/// logind announces `BlockInhibited` when a `block-weak` lock comes or goes,
/// not `BlockWeakInhibited`. So a change of either one means reading both,
/// which a property cache would get wrong.
pub async fn watch_blocked(manager: &ManagerProxy<'_>, report: impl FnMut(What) -> bool) {
    if let Err(error) = follow_blocked(manager, report).await {
        eprintln!("Could not follow logind's inhibitors: {error}");
    }
}

async fn follow_blocked(
    manager: &ManagerProxy<'_>,
    mut report: impl FnMut(What) -> bool,
) -> zbus::Result<()> {
    let proxy = manager.inner();
    let mut changes = PropertiesProxy::builder(proxy.connection())
        .destination(proxy.destination())?
        .path(proxy.path())?
        .build()
        .await?
        .receive_properties_changed()
        .await?;
    let mut last = blocked(manager).await;
    if !report(last) {
        return Ok(());
    }
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else {
            continue;
        };
        let concerns = |name: &str| matches!(name, "BlockInhibited" | "BlockWeakInhibited");
        if !args.changed_properties().keys().any(|name| concerns(name))
            && !args
                .invalidated_properties()
                .iter()
                .any(|name| concerns(name))
        {
            continue;
        }
        let now = blocked(manager).await;
        if now != last {
            last = now;
            if !report(now) {
                break;
            }
        }
    }
    Ok(())
}

/// Those whose locks keep the system from sleeping. Delaying locks are left
/// out: they only hold it back for a moment.
pub async fn sleep_blockers(manager: &ManagerProxy<'_>) -> zbus::Result<Vec<Blocker>> {
    let locks = manager.list_inhibitors().await?;
    Ok(locks
        .into_iter()
        .filter(|(what, _, _, mode, ..)| {
            What::parse(what).contains(What::SLEEP) && matches!(&**mode, "block" | "block-weak")
        })
        .map(|(_, who, why, ..)| Blocker { who, why })
        .collect())
}
