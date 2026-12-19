// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the mock logind of the other tests cannot tell: how the one of this
//! system reports the locks. It takes a sleep lock for a moment, so it only
//! runs when asked:
//!
//! ```sh
//! cargo test -p fluo-logind --test real_logind -- --ignored
//! ```

use std::time::Duration;

use fluo_logind::{ManagerProxy, What, inhibit_weakly, watch_blocked};
use tokio::{sync::mpsc::UnboundedReceiver, time::timeout};
use zbus::Connection;

/// Waits for a report that says whether sleep is held back
async fn sleep_becomes(reports: &mut UnboundedReceiver<What>, held: bool) {
    let found = async {
        while let Some(what) = reports.recv().await {
            if what.contains(What::SLEEP) == held {
                return;
            }
        }
        panic!("logind went away");
    };
    timeout(Duration::from_secs(5), found)
        .await
        .unwrap_or_else(|_| panic!("no report of sleep held back: {held}"));
}

#[tokio::test]
#[ignore = "takes a sleep lock from the logind of this system"]
async fn reports_weak_sleep_locks_as_they_come_and_go() {
    let connection = Connection::system().await.unwrap();
    let manager = ManagerProxy::new(&connection).await.unwrap();
    let (sender, mut reports) = tokio::sync::mpsc::unbounded_channel();
    let watched = manager.clone();
    let watch = tokio::spawn(async move {
        watch_blocked(&watched, |what| sender.send(what).is_ok()).await;
    });
    let first = reports.recv().await.expect("logind did not answer");
    assert!(
        !first.contains(What::SLEEP),
        "something else holds sleep back: close it and run this again"
    );

    let lock = inhibit_weakly(&manager, What::SLEEP, "Fluo test", "Testing")
        .await
        .unwrap();
    sleep_becomes(&mut reports, true).await;
    drop(lock);
    sleep_becomes(&mut reports, false).await;
    watch.abort();
}
