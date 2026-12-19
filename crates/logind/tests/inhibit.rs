// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Inhibitor locks, and what they hold back, from a mock logind on a private
//! bus.

mod common;

use std::{
    fs,
    io::Write,
    sync::{Arc, Mutex},
    time::Duration,
};

use common::Bus;
use fluo_logind::{
    Blocker, ManagerProxy, Mode, What, blocked, inhibit, inhibit_weakly, sleep_blockers,
    watch_blocked,
};
use rustix::io::{FdFlags, fcntl_getfd};
use zbus::{Connection, fdo, interface, zvariant::OwnedFd};

/// The calls it got, and the write ends of the pipes it handed out
#[derive(Clone, Default)]
struct Manager {
    calls: Arc<Mutex<Vec<String>>>,
    writers: Arc<Mutex<Vec<fs::File>>>,
    /// Before systemd 257
    old: bool,
    block: String,
    block_weak: String,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn inhibit(
        &self,
        what: String,
        who: String,
        why: String,
        mode: String,
    ) -> fdo::Result<OwnedFd> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{what} {who} {why} {mode}"));
        if self.old && mode == "block-weak" {
            return Err(fdo::Error::InvalidArgs("Invalid mode specification".into()));
        }
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = fs::File::from(std::os::fd::OwnedFd::from(writer));
        self.writers.lock().unwrap().push(writer);
        Ok(std::os::fd::OwnedFd::from(reader).into())
    }

    fn list_inhibitors(&self) -> Vec<(String, String, String, String, u32, u32)> {
        let lock = |what: &str, who: &str, mode: &str| {
            let why = format!("{who} is busy");
            (what.into(), who.into(), why, mode.into(), 1000, 1)
        };
        vec![
            lock("sleep", "Player", "block-weak"),
            lock("shutdown:sleep", "Updates", "block"),
            lock("sleep", "Network", "delay"),
            lock("idle", "Browser", "block"),
        ]
    }

    #[zbus(property)]
    fn block_inhibited(&self) -> String {
        self.block.clone()
    }

    #[zbus(property)]
    fn block_weak_inhibited(&self) -> String {
        self.block_weak.clone()
    }
}

/// The bus and a proxy to the mock served on it, with the mock's connection
async fn serve(logind: Manager) -> Option<(Bus, tempfile::TempDir, Connection, Connection)> {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return None;
    };
    let service = bus.connect().await;
    service
        .object_server()
        .at("/org/freedesktop/login1", logind)
        .await
        .unwrap();
    service
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();
    let client = bus.connect().await;
    Some((bus, dir, service, client))
}

#[tokio::test]
async fn takes_weak_locks_or_block_ones_before_systemd_257() {
    for (old, modes) in [
        (false, &["block-weak"][..]),
        (true, &["block-weak", "block"][..]),
    ] {
        let logind = Manager {
            old,
            ..Default::default()
        };
        let Some((_bus, _dir, _service, client)) = serve(logind.clone()).await else {
            return;
        };
        let manager = ManagerProxy::new(&client).await.unwrap();
        let _inhibitor = inhibit_weakly(&manager, What::SLEEP, "Test", "Testing")
            .await
            .unwrap();
        let asked: Vec<String> = modes
            .iter()
            .map(|mode| format!("sleep Test Testing {mode}"))
            .collect();
        assert_eq!(*logind.calls.lock().unwrap(), asked);
    }
}

#[tokio::test]
async fn tells_what_is_held_back_and_by_whom() {
    let logind = Manager {
        block: "handle-lid-switch".into(),
        block_weak: "sleep".into(),
        ..Default::default()
    };
    let Some((_bus, _dir, service, client)) = serve(logind).await else {
        return;
    };
    let manager = ManagerProxy::new(&client).await.unwrap();
    let held_back = What::HANDLE_LID_SWITCH | What::SLEEP;
    assert_eq!(blocked(&manager).await, held_back);

    let blockers = sleep_blockers(&manager).await.unwrap();
    let blocker = |who: &str| Blocker {
        who: who.into(),
        why: format!("{who} is busy"),
    };
    assert_eq!(blockers, [blocker("Player"), blocker("Updates")]);

    let (reports, mut reported) = tokio::sync::mpsc::unbounded_channel();
    let watch = tokio::spawn(async move {
        watch_blocked(&manager, |what| reports.send(what).is_ok()).await;
    });
    assert_eq!(reported.recv().await, Some(held_back));

    let iface = service
        .object_server()
        .interface::<_, Manager>("/org/freedesktop/login1")
        .await
        .unwrap();
    iface.get_mut().await.block = "handle-lid-switch:idle".into();
    iface
        .get()
        .await
        .block_inhibited_changed(iface.signal_emitter())
        .await
        .unwrap();
    assert_eq!(reported.recv().await, Some(held_back | What::IDLE));

    // logind says BlockInhibited when a weak lock comes or goes, too
    iface.get_mut().await.block_weak = String::new();
    iface
        .get()
        .await
        .block_inhibited_changed(iface.signal_emitter())
        .await
        .unwrap();
    let report = tokio::time::timeout(Duration::from_secs(5), reported.recv()).await;
    assert_eq!(report, Ok(Some(What::HANDLE_LID_SWITCH | What::IDLE)));

    // As it would if it named the property the lock is in
    iface.get_mut().await.block_weak = "sleep".into();
    iface
        .get()
        .await
        .block_weak_inhibited_changed(iface.signal_emitter())
        .await
        .unwrap();
    let report = tokio::time::timeout(Duration::from_secs(5), reported.recv()).await;
    assert_eq!(report, Ok(Some(held_back | What::IDLE)));
    watch.abort();
}

// Writing fails once no one holds the read end
fn held(file: &mut fs::File) -> bool {
    file.write_all(b"x").is_ok()
}

#[tokio::test]
async fn takes_and_releases_inhibitor_locks() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let logind = Manager::default();
    let service = bus.connect().await;
    service
        .object_server()
        .at("/org/freedesktop/login1", logind.clone())
        .await
        .unwrap();
    service
        .request_name("org.freedesktop.login1")
        .await
        .unwrap();

    let client = bus.connect().await;
    let manager = ManagerProxy::new(&client).await.unwrap();
    let inhibitor = inhibit(
        &manager,
        What::SLEEP | What::IDLE,
        "Test",
        "Testing",
        Mode::Block,
    )
    .await
    .unwrap();
    assert_eq!(
        *logind.calls.lock().unwrap(),
        ["sleep:idle Test Testing block"]
    );
    // Children do not inherit it
    assert!(fcntl_getfd(&inhibitor).unwrap().contains(FdFlags::CLOEXEC));

    let mut writer = logind.writers.lock().unwrap().pop().unwrap();
    assert!(held(&mut writer));
    drop(inhibitor);
    assert!(!held(&mut writer));

    // logind is never asked for nothing
    let error = inhibit(&manager, What::empty(), "Test", "Testing", Mode::Delay).await;
    assert!(error.is_err());
    assert_eq!(logind.calls.lock().unwrap().len(), 1);
}
