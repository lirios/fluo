// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A sound server of its own, with no hardware: pipewire, wireplumber and
//! pipewire-pulse in their own directories, on their own D-Bus bus. Nothing
//! here reaches the server of the session.

// Each test binary uses only some of the helpers
#![allow(dead_code)]

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(10);

const PROGRAMS: [&str; 7] = [
    "dbus-daemon",
    "pipewire",
    "wireplumber",
    "pipewire-pulse",
    "pactl",
    "pacat",
    "parec",
];

/// WirePlumber without the monitors that find the devices of the computer
const NO_HARDWARE: &str = "wireplumber.profiles = {
  main = {
    hardware.audio = disabled
    hardware.bluetooth = disabled
    hardware.video-capture = disabled
  }
}
";

/// A process that is killed when it is dropped
pub struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct SoundServer {
    dir: PathBuf,
    // Dropped in this order, the clients of the others first
    pulse: Option<Running>,
    _wireplumber: Running,
    _pipewire: Running,
    _bus: Running,
}

impl SoundServer {
    /// Starts a server in `dir`, which must be short enough for the path of a
    /// socket. None, after saying why, when the programs are not installed.
    pub fn start(dir: &Path) -> Option<SoundServer> {
        let path = std::env::var_os("PATH")?;
        let missing = PROGRAMS
            .iter()
            .find(|program| !std::env::split_paths(&path).any(|dir| dir.join(program).is_file()));
        if let Some(program) = missing {
            eprintln!("Skipped: it needs {program}");
            return None;
        }

        let run = dir.join("run");
        let fragments = dir.join("config/wireplumber/wireplumber.conf.d");
        fs::create_dir_all(&run).unwrap();
        fs::create_dir_all(&fragments).unwrap();
        fs::create_dir_all(dir.join("state")).unwrap();
        fs::write(fragments.join("90-test.conf"), NO_HARDWARE).unwrap();
        // Without service directories, nothing is activated on it
        fs::write(
            dir.join("bus.conf"),
            format!(
                r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path={}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#,
                run.join("bus").display()
            ),
        )
        .unwrap();

        let dir = dir.to_path_buf();
        let config = format!("--config-file={}", dir.join("bus.conf").display());
        let bus = spawn(&dir, "dbus-daemon", &[&config, "--nofork"]);
        wait_until("the bus", || run.join("bus").exists());
        let pipewire = spawn(&dir, "pipewire", &[]);
        wait_until("pipewire", || run.join("pipewire-0").exists());
        let wireplumber = spawn(&dir, "wireplumber", &[]);
        let mut server = SoundServer {
            dir,
            pulse: None,
            _wireplumber: wireplumber,
            _pipewire: pipewire,
            _bus: bus,
        };
        server.start_pulse();
        // Nothing may be tried on the hardware of the computer
        assert_eq!(server.pactl(&["list", "short", "cards"]), "");
        Some(server)
    }

    /// Where the server is, for libpulse
    pub fn address(&self) -> String {
        format!("unix:{}", self.dir.join("run/pulse/native").display())
    }

    /// Starts pipewire-pulse, and waits until wireplumber has set a default
    pub fn start_pulse(&mut self) {
        self.pulse = Some(spawn(&self.dir, "pipewire-pulse", &[]));
        wait_until("the default output", || {
            self.try_pactl(&["get-default-sink"])
                .is_some_and(|sink| sink == "auto_null")
        });
    }

    pub fn stop_pulse(&mut self) {
        self.pulse = None;
    }

    /// Asks pactl, and returns what it says
    #[track_caller]
    pub fn pactl(&self, args: &[&str]) -> String {
        self.try_pactl(args)
            .unwrap_or_else(|| panic!("pactl {args:?} failed"))
    }

    fn try_pactl(&self, args: &[&str]) -> Option<String> {
        let output = command(&self.dir, "pactl")
            .env("LC_ALL", "C")
            .args(args)
            .stderr(Stdio::null())
            .output()
            .unwrap();
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// The volumes of the channels of a device, as percentages
    #[track_caller]
    pub fn volume(&self, command: &str, name: &str) -> Vec<String> {
        self.pactl(&[command, name])
            .split_whitespace()
            .filter(|word| word.ends_with('%'))
            .map(str::to_owned)
            .collect()
    }

    /// Adds an output that plays to nowhere
    pub fn add_output(&self, name: &str, description: &str) -> String {
        self.pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={name}"),
            &format!("sink_properties=device.description={description}"),
        ])
    }

    /// Adds an input that records silence
    pub fn add_input(&self, name: &str) -> String {
        self.pactl(&[
            "load-module",
            "module-null-sink",
            &format!("sink_name={name}"),
            "media.class=Audio/Source/Virtual",
        ])
    }

    /// Plays silence, as an application with these properties
    pub fn play(&self, properties: &[&str]) -> Running {
        self.stream("pacat", properties, "/dev/zero")
    }

    /// Records and throws away, as an application with these properties
    pub fn record(&self, properties: &[&str]) -> Running {
        self.stream("parec", properties, "/dev/null")
    }

    fn stream(&self, program: &str, properties: &[&str], file: &str) -> Running {
        let properties: Vec<String> = properties
            .iter()
            .map(|property| format!("--property={property}"))
            .collect();
        Running(
            command(&self.dir, program)
                .args(properties)
                .arg(file)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }
}

/// A program that only knows of the private server
fn command(dir: &Path, program: &str) -> Command {
    let run = dir.join("run");
    let bus = format!("unix:path={}", run.join("bus").display());
    let mut command = Command::new(program);
    for name in [
        "PIPEWIRE_REMOTE",
        "PIPEWIRE_RUNTIME_DIR",
        "PULSE_RUNTIME_PATH",
        "PULSE_COOKIE",
        "DISPLAY",
        "WAYLAND_DISPLAY",
    ] {
        command.env_remove(name);
    }
    command
        .env("HOME", dir)
        .env("XDG_RUNTIME_DIR", &run)
        .env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env(
            "PULSE_SERVER",
            format!("unix:{}", run.join("pulse/native").display()),
        )
        .env("DBUS_SESSION_BUS_ADDRESS", &bus)
        .env("DBUS_SYSTEM_BUS_ADDRESS", &bus);
    command
}

/// Starts a daemon, which logs to a file in `dir`
fn spawn(dir: &Path, program: &str, args: &[&str]) -> Running {
    let log = File::create(dir.join(format!("{program}.log"))).unwrap();
    let mut command = command(dir, program);
    // A server must not look for another server
    command.env_remove("PULSE_SERVER");
    Running(
        command
            .args(args)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    )
}

#[track_caller]
fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}
