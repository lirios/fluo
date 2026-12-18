// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs fluo-session against private buses, a fake compositor and probe
//! applications that write down what they get.

#![allow(dead_code)]

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::Duration,
};

use tempfile::TempDir;
use zbus::{Connection, fdo::DBusProxy, names::BusName};

pub const MANAGER: &str = "io.liri.Fluo.SessionManager";
pub const LAUNCHER: &str = "io.liri.Fluo.Launcher";
pub const LAUNCHER_PATH: &str = "/io/liri/Fluo/Launcher";
pub const PROBE_ID: &str = "org.example.Probe";

/// A dbus-daemon of its own
pub struct Bus {
    child: Child,
    pub address: String,
}

impl Bus {
    /// None when dbus-daemon is not installed
    pub fn start(dir: &Path, name: &str, service_dir: Option<&Path>) -> Option<Bus> {
        let services = service_dir
            .map(|dir| format!("<servicedir>{}</servicedir>", dir.display()))
            .unwrap_or_default();
        let config = dir.join(format!("{name}.conf"));
        fs::write(
            &config,
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:dir={}</listen>
  <auth>EXTERNAL</auth>
  <!-- The probe exits without taking its name -->
  <limit name="service_start_timeout">1000</limit>
  {services}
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
            // Activated services must see only what the session tells the bus
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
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

    pub async fn connect(&self) -> Connection {
        zbus::connection::Builder::address(self.address.as_str())
            .unwrap()
            .build()
            .await
            .unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// The buses go before their directory
pub struct Fixture {
    pub bus: Bus,
    pub system: Bus,
    pub env: HashMap<String, String>,
    pub dir: TempDir,
}

// A failed test kills the session, which leaves its children behind
impl Drop for Fixture {
    fn drop(&mut self) {
        let pids = fs::read_to_string(self.path("pids")).unwrap_or_default();
        for pid in pids
            .lines()
            .filter_map(|pid| pid.trim().parse::<i32>().ok())
        {
            if let Some(pid) = rustix::process::Pid::from_raw(pid) {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
        }
    }
}

impl Fixture {
    /// None when dbus-daemon is not installed, and the test is skipped
    pub fn new() -> Option<Fixture> {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for sub in [
            "home",
            "config/autostart",
            "data/applications",
            "share",
            "etc",
            "work",
            "services",
        ] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join("run"))
            .unwrap();
        fs::create_dir_all(root.join("buses/session")).unwrap();
        fs::create_dir_all(root.join("buses/system")).unwrap();

        let Some(bus) = Bus::start(
            &root.join("buses/session"),
            "session",
            Some(&root.join("services")),
        ) else {
            eprintln!("Skipping: dbus-daemon is not available");
            return None;
        };
        let system = Bus::start(&root.join("buses/system"), "system", None)?;

        write_script(&root.join("compositor.sh"), COMPOSITOR);
        write_script(&root.join("probe.sh"), PROBE);
        write_script(&root.join("envprobe.sh"), ENV_PROBE);
        fs::write(
            root.join("services/org.example.EnvProbe.service"),
            format!(
                "[D-BUS Service]\nName=org.example.EnvProbe\nExec={}\n",
                root.join("envprobe.sh").display()
            ),
        )
        .unwrap();
        fs::write(
            root.join(format!("data/applications/{PROBE_ID}.desktop")),
            format!(
                "[Desktop Entry]\nType=Application\nName=Probe\nExec={probe} launched %U\n\
                 Path={work}\nActions=second;\n\n[Desktop Action second]\nName=Second\n\
                 Exec={probe} action\n",
                probe = root.join("probe.sh").display(),
                work = root.join("work").display(),
            ),
        )
        .unwrap();
        fs::write(
            root.join("config/autostart/autostarted.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName=Autostarted\nExec={} autostart\n\
                 OnlyShowIn=Fluo;\n",
                root.join("probe.sh").display()
            ),
        )
        .unwrap();
        fs::write(
            root.join("config/autostart/other.desktop"),
            format!(
                "[Desktop Entry]\nType=Application\nName=Other\nExec={} other\nOnlyShowIn=KDE;\n",
                root.join("probe.sh").display()
            ),
        )
        .unwrap();

        let path = |sub: &str| root.join(sub).to_string_lossy().into_owned();
        let env = HashMap::from([
            ("PATH".to_owned(), std::env::var("PATH").unwrap_or_default()),
            ("HOME".to_owned(), path("home")),
            ("XDG_CONFIG_HOME".to_owned(), path("config")),
            ("XDG_CONFIG_DIRS".to_owned(), path("etc")),
            ("XDG_DATA_HOME".to_owned(), path("data")),
            ("XDG_DATA_DIRS".to_owned(), path("share")),
            ("XDG_RUNTIME_DIR".to_owned(), path("run")),
            ("SETTEI_SCHEMA_DIR".to_owned(), path("schemas")),
            ("DBUS_SESSION_BUS_ADDRESS".to_owned(), bus.address.clone()),
            ("DBUS_SYSTEM_BUS_ADDRESS".to_owned(), system.address.clone()),
            ("FLUO_COMPOSITOR".to_owned(), path("compositor.sh")),
            (
                "FLUO_TEST_DIR".to_owned(),
                root.to_string_lossy().into_owned(),
            ),
        ]);
        Some(Fixture {
            dir,
            bus,
            system,
            env,
        })
    }

    pub fn path(&self, sub: &str) -> PathBuf {
        self.dir.path().join(sub)
    }

    pub fn session(&self, args: &[&str]) -> tokio::process::Child {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_fluo-session"))
            .args(args)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap()
    }

    pub async fn logout(&self) -> ExitStatus {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_fluo-session"))
            .arg("--logout")
            .env_clear()
            .envs(&self.env)
            .status()
            .await
            .unwrap()
    }

    /// Lines the fake processes wrote to the shared log, in order
    pub fn log(&self) -> Vec<String> {
        fs::read_to_string(self.path("log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// The environment a probe wrote, once it has
    pub async fn env_of(&self, file: &str) -> HashMap<String, String> {
        let text = wait_for_file(&self.path(file)).await;
        text.lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }
}

fn write_script(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

// Says it is ready, or not, as the test asks
const COMPOSITOR: &str = r#"#!/bin/bash
dir="$FLUO_TEST_DIR"
echo $$ >> "$dir/pids"
printf '%s\n' "$@" > "$dir/compositor.args"
env > "$dir/compositor.env.tmp" && mv "$dir/compositor.env.tmp" "$dir/compositor.env"
case "$FLUO_TEST_COMPOSITOR" in
    exit) exit 3 ;;
    close) exec {FLUO_READY_FD}>&-; exit 0 ;;
esac
trap 'echo compositor-stopped >> "$dir/log"; exit 0' TERM
: > "$dir/compositor.trapped"
echo "WAYLAND_DISPLAY=wayland-test" >&"$FLUO_READY_FD"
if [ -n "$FLUO_TEST_DISPLAY" ]; then
    sleep 0.5
    echo "DISPLAY=$FLUO_TEST_DISPLAY" >&"$FLUO_READY_FD"
fi
sleep 1000 &
wait
"#;

// Writes down its arguments, environment and directory, named by its first argument
const PROBE: &str = r#"#!/bin/bash
dir="$FLUO_TEST_DIR"
echo $$ >> "$dir/pids"
name="$1"
shift
printf '%s\n' "$@" > "$dir/$name.args"
pwd > "$dir/$name.pwd"
env > "$dir/$name.env.tmp" && mv "$dir/$name.env.tmp" "$dir/$name.env"
trap 'echo "$name-stopped" >> "$dir/log"; exit 0' TERM
sleep 1000 &
wait
"#;

// Activated over D-Bus: writes down the activation environment
const ENV_PROBE: &str = r#"#!/bin/bash
env > "$FLUO_TEST_DIR/activation.env.tmp"
mv "$FLUO_TEST_DIR/activation.env.tmp" "$FLUO_TEST_DIR/activation.env"
"#;

pub async fn wait_for_file(path: &Path) -> String {
    for _ in 0..200 {
        if let Ok(text) = fs::read_to_string(path) {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{} never appeared", path.display());
}

pub async fn wait_for_name(connection: &Connection, name: &str) {
    let dbus = DBusProxy::new(connection).await.unwrap();
    for _ in 0..200 {
        let bus_name = BusName::try_from(name).unwrap();
        if dbus.name_has_owner(bus_name).await.unwrap_or(false) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{name} never appeared on the bus");
}

pub async fn wait_for_exit(session: &mut tokio::process::Child) -> ExitStatus {
    tokio::time::timeout(Duration::from_secs(20), session.wait())
        .await
        .expect("the session did not exit")
        .unwrap()
}

/// Starts an application through the session, returning the D-Bus error name on failure
pub async fn launch(connection: &Connection, app_id: &str, uris: &[&str]) -> Result<(), String> {
    let reply = connection
        .call_method(
            Some(LAUNCHER),
            LAUNCHER_PATH,
            Some(LAUNCHER),
            "LaunchApplication",
            &(app_id, uris),
        )
        .await;
    reply.map(|_| ()).map_err(error_name)
}

pub async fn launch_action(
    connection: &Connection,
    app_id: &str,
    action: &str,
) -> Result<(), String> {
    let reply = connection
        .call_method(
            Some(LAUNCHER),
            LAUNCHER_PATH,
            Some(LAUNCHER),
            "LaunchAction",
            &(app_id, action),
        )
        .await;
    reply.map(|_| ()).map_err(error_name)
}

fn error_name(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        error => error.to_string(),
    }
}

/// Asks the bus to start the activatable probe, and returns what it saw
pub async fn activation_env(fixture: &Fixture, connection: &Connection) -> HashMap<String, String> {
    let _ = fs::remove_file(fixture.path("activation.env"));
    let dbus = DBusProxy::new(connection).await.unwrap();
    // The probe exits without taking its name, which the bus reports as an error
    let name = zbus::names::WellKnownName::try_from("org.example.EnvProbe").unwrap();
    let _ = dbus.start_service_by_name(name, 0).await;
    fixture.env_of("activation.env").await
}

/// A connection for a mock service, whose methods run in the test's runtime
pub async fn mock_connection(bus: &Bus) -> Connection {
    let connection = zbus::connection::Builder::address(bus.address.as_str())
        .unwrap()
        .internal_executor(false)
        .build()
        .await
        .unwrap();
    let executor = connection.clone();
    tokio::spawn(async move {
        loop {
            executor.executor().tick().await;
        }
    });
    connection
}

/// What a mock was asked, in order
#[derive(Clone, Default)]
pub struct Calls(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl Calls {
    pub fn push(&self, call: impl Into<String>) {
        self.0.lock().unwrap().push(call.into());
    }

    pub fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    pub fn position(&self, prefix: &str) -> Option<usize> {
        self.all().iter().position(|call| call.starts_with(prefix))
    }

    pub async fn wait_for(&self, prefix: &str) -> String {
        for _ in 0..200 {
            if let Some(call) = self.all().into_iter().find(|call| call.starts_with(prefix)) {
                return call;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no call {prefix} in {:?}", self.all());
    }
}
