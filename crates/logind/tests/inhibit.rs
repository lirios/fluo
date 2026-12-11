// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Inhibitor locks from a mock logind on a private bus.

mod common;

use std::{
    fs,
    io::Write,
    sync::{Arc, Mutex},
};

use common::Bus;
use fluo_logind::{ManagerProxy, Mode, What, inhibit};
use rustix::io::{FdFlags, fcntl_getfd};
use zbus::{interface, zvariant::OwnedFd};

/// The calls it got, and the write ends of the pipes it handed out
#[derive(Clone, Default)]
struct Manager {
    calls: Arc<Mutex<Vec<String>>>,
    writers: Arc<Mutex<Vec<fs::File>>>,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Manager {
    fn inhibit(&self, what: String, who: String, why: String, mode: String) -> OwnedFd {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{what} {who} {why} {mode}"));
        let (reader, writer) = std::io::pipe().unwrap();
        let writer = fs::File::from(std::os::fd::OwnedFd::from(writer));
        self.writers.lock().unwrap().push(writer);
        std::os::fd::OwnedFd::from(reader).into()
    }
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
