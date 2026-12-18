// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the tests share: the built modules, and a private bus that stands in for
//! the system bus and the session bus.

// Each test uses only some of what they share, and holds the rest until it ends
#![allow(dead_code)]

#[path = "../../crates/logind/tests/common/mod.rs"]
mod bus;

use std::path::PathBuf;

pub use bus::Bus;
use tempfile::TempDir;

pub struct Setup {
    /// Where the QML modules were built
    pub modules: PathBuf,
    pub bus: Bus,
    /// Dropped after the bus, which has its socket there
    pub dir: TempDir,
}

/// None, after saying why, when the modules were not built. It must be called
/// before any thread is started.
pub fn setup() -> Option<Setup> {
    let Some(modules) = std::env::var_os("FLUO_QML_DIR").map(PathBuf::from) else {
        eprintln!("Skipped: it needs the built QML modules, run it with cargo xtask test");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::start(dir.path()).expect("dbus-daemon");
    // Safety: there is no other thread yet
    unsafe {
        std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &bus.address);
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &bus.address);
    }
    Some(Setup { modules, bus, dir })
}
