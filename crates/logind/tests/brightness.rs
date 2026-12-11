// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Writing brightness through a mock logind on a private bus.

mod common;

use std::{
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use common::Bus;
use fluo_logind::{AUTO_SESSION, brightness::Writer};
use zbus::{interface, zvariant::OwnedObjectPath};

const SESSION_PATH: &str = "/org/freedesktop/login1/session/_31";

type Calls = Arc<Mutex<Vec<String>>>;

/// Records which session each call reached
struct Session {
    path: &'static str,
    calls: Calls,
}

#[interface(name = "org.freedesktop.login1.Session")]
impl Session {
    fn set_brightness(&self, subsystem: String, name: String, brightness: u32) {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{} {subsystem} {name} {brightness}", self.path));
    }
}

/// SetBrightness has no reply, so wait for it to arrive
fn wait_for(calls: &Calls, count: usize) -> Vec<String> {
    for _ in 0..200 {
        let calls = calls.lock().unwrap().clone();
        if calls.len() >= count {
            return calls;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("only got {:?}", calls.lock().unwrap());
}

#[test]
fn writes_through_the_given_or_the_callers_session() {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return;
    };
    let calls = Calls::default();
    let _logind = zbus::blocking::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .name("org.freedesktop.login1")
        .unwrap()
        .serve_at(
            SESSION_PATH,
            Session {
                path: SESSION_PATH,
                calls: calls.clone(),
            },
        )
        .unwrap()
        .serve_at(
            AUTO_SESSION,
            Session {
                path: AUTO_SESSION,
                calls: calls.clone(),
            },
        )
        .unwrap()
        .build()
        .unwrap();

    let client = bus.connect_blocking();
    let session = OwnedObjectPath::try_from(SESSION_PATH).unwrap();
    Writer::new(&client, Some(session))
        .unwrap()
        .set_backlight("intel_backlight", 4800)
        .unwrap();
    Writer::new(&client, None)
        .unwrap()
        .set_backlight("acpi_video0", 1)
        .unwrap();

    let mut calls = wait_for(&calls, 2);
    calls.sort();
    assert_eq!(
        calls,
        [
            format!("{SESSION_PATH} backlight intel_backlight 4800"),
            format!("{AUTO_SESSION} backlight acpi_video0 1"),
        ]
    );
}
