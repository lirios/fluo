// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs the portal against a private bus, which stands in for both the
//! session and the system bus, and an XDG tree of its own.

#![allow(dead_code)]

use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

use serde::de::DeserializeOwned;
use settei::schema::CompiledSchemas;
use tempfile::TempDir;
use zbus::{Connection, fdo::DBusProxy, names::BusName, zvariant::DynamicType};

pub const NAME: &str = "org.freedesktop.impl.portal.desktop.fluo";
pub const PATH: &str = "/org/freedesktop/portal/desktop";

/// A dbus-daemon of its own
pub struct Bus {
    child: Child,
    pub address: String,
}

impl Bus {
    /// None when dbus-daemon is not installed
    fn start(dir: &Path) -> Option<Bus> {
        let config = dir.join("bus.conf");
        fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                dir.display()
            ),
        )
        .unwrap();
        let mut child = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .ok()?;
        let mut address = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        Some(Bus {
            child,
            address: address.trim().to_owned(),
        })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The bus, the portals started on it, and their directory
pub struct Fixture {
    pub portals: Vec<Child>,
    pub bus: Bus,
    pub dir: TempDir,
    /// The program the portals take calls from: this test, unless changed
    pub frontend: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for portal in &mut self.portals {
            let _ = portal.kill();
            let _ = portal.wait();
        }
    }
}

impl Fixture {
    /// None when dbus-daemon is not installed, and the test is skipped
    pub fn new() -> Option<Fixture> {
        let dir = tempfile::tempdir().unwrap();
        for sub in [
            "home",
            "config",
            "config-dirs",
            "data/applications",
            "share/applications",
            "schemas",
        ] {
            fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dir.path().join("run"))
            .unwrap();
        let settings = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
        CompiledSchemas::compile_dir(settings, true)
            .unwrap()
            .write_to_dir(&dir.path().join("schemas"))
            .unwrap();
        let Some(bus) = Bus::start(dir.path()) else {
            eprintln!("Skipped: dbus-daemon is not installed");
            return None;
        };
        Some(Fixture {
            portals: Vec::new(),
            bus,
            dir,
            frontend: std::env::current_exe().unwrap(),
        })
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_xdg-desktop-portal-fluo"));
        command
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_CONFIG_DIRS", self.path("config-dirs"))
            .env("XDG_DATA_HOME", self.path("data"))
            .env("XDG_DATA_DIRS", self.path("share"))
            .env("XDG_RUNTIME_DIR", self.path("run"))
            .env("XDG_CURRENT_DESKTOP", "Fluo")
            .env("FLUO_XDG_DESKTOP_PORTAL_PATH", &self.frontend)
            .env("SETTEI_BACKEND", "memory")
            .env("SETTEI_SCHEMA_DIR", self.path("schemas"))
            .env("DBUS_SESSION_BUS_ADDRESS", &self.bus.address)
            .env("DBUS_SYSTEM_BUS_ADDRESS", &self.bus.address);
        command
    }

    /// Starts a portal and waits until it owns its name
    pub async fn start(&mut self, args: &[&str]) {
        let child = self.command().args(args).spawn().unwrap();
        let pid = child.id();
        self.portals.push(child);
        let connection = self.connect().await;
        let dbus = DBusProxy::new(&connection).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let name = BusName::try_from(NAME).unwrap();
            if let Ok(owner) = dbus.get_name_owner(name).await {
                let owner = BusName::from(owner);
                if dbus.get_connection_unix_process_id(owner).await.ok() == Some(pid) {
                    return;
                }
            }
            if let Some(status) = self.portals.last_mut().unwrap().try_wait().unwrap() {
                panic!("the portal exited with {status}");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the portal did not take its name");
    }

    /// Waits for portal number `index` to exit
    pub async fn exit_status(&mut self, index: usize) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(status) = self.portals[index].try_wait().unwrap() {
                return status;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("portal {index} did not exit");
    }

    pub fn builder(&self) -> zbus::connection::Builder<'_> {
        zbus::connection::Builder::address(self.bus.address.as_str()).unwrap()
    }

    pub async fn connect(&self) -> Connection {
        self.builder().build().await.unwrap()
    }

    pub fn write(&self, name: &str, text: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// Calls the portal and returns the reply's body
pub async fn call<B, R>(
    connection: &Connection,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<R>
where
    B: serde::Serialize + DynamicType,
    R: DeserializeOwned + zbus::zvariant::Type,
{
    let reply = connection
        .call_method(Some(NAME), PATH, Some(interface), method, body)
        .await?;
    reply.body().deserialize()
}

/// The name of a D-Bus error
pub fn error_name(error: &zbus::Error) -> Option<String> {
    match error {
        zbus::Error::MethodError(name, _, _) => Some(name.to_string()),
        _ => None,
    }
}
