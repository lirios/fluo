// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The systemd user manager: environment, the session targets, and scopes
//! for the applications the session launches.

use std::{future::Future, time::Duration};

use futures_util::StreamExt;
use zbus::{
    Connection, fdo,
    names::BusName,
    proxy,
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

pub(crate) const SESSION_TARGET: &str = "fluo-session.target";
pub(crate) const SHUTDOWN_TARGET: &str = "fluo-session-shutdown.target";
const GRAPHICAL_SESSION_TARGET: &str = "graphical-session.target";

#[proxy(
    interface = "org.freedesktop.systemd1.Manager",
    default_service = "org.freedesktop.systemd1",
    default_path = "/org/freedesktop/systemd1"
)]
pub(crate) trait Manager {
    fn set_environment(&self, assignments: &[&str]) -> zbus::Result<()>;
    fn unset_environment(&self, names: &[&str]) -> zbus::Result<()>;
    fn start_unit(&self, name: &str, mode: &str) -> zbus::Result<OwnedObjectPath>;
    #[allow(clippy::type_complexity)]
    fn start_transient_unit(
        &self,
        name: &str,
        mode: &str,
        properties: &[(&str, Value<'_>)],
        aux: &[(&str, &[(&str, Value<'_>)])],
    ) -> zbus::Result<OwnedObjectPath>;
    fn get_unit(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    fn subscribe(&self) -> zbus::Result<()>;
    #[zbus(signal)]
    fn job_removed(
        &self,
        id: u32,
        job: ObjectPath<'_>,
        unit: &str,
        result: &str,
    ) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.freedesktop.systemd1.Unit",
    default_service = "org.freedesktop.systemd1"
)]
pub(crate) trait Unit {
    #[zbus(property)]
    fn active_state(&self) -> zbus::Result<String>;
}

#[derive(Clone)]
pub(crate) struct Systemd {
    connection: Connection,
    manager: ManagerProxy<'static>,
}

impl Systemd {
    /// The user manager, unless it is missing or another graphical session uses it
    pub(crate) async fn detect(connection: &Connection) -> Result<Self, String> {
        let dbus = fdo::DBusProxy::new(connection)
            .await
            .map_err(|error| error.to_string())?;
        let name = BusName::try_from("org.freedesktop.systemd1").map_err(|e| e.to_string())?;
        if !dbus.name_has_owner(name).await.unwrap_or(false) {
            return Err("systemd is not on the session bus".into());
        }
        let manager = ManagerProxy::new(connection)
            .await
            .map_err(|error| error.to_string())?;
        let systemd = Self {
            connection: connection.clone(),
            manager,
        };
        // graphical-session.target belongs to whichever session started it
        if let Some(state) = systemd.active_state(GRAPHICAL_SESSION_TARGET).await
            && state != "inactive"
            && state != "failed"
        {
            return Err(format!(
                "{GRAPHICAL_SESSION_TARGET} is already {state}, another graphical session runs"
            ));
        }
        // Job signals are only sent to subscribers
        systemd
            .manager
            .subscribe()
            .await
            .map_err(|error| format!("could not subscribe to systemd: {error}"))?;
        Ok(systemd)
    }

    async fn unit(&self, name: &str) -> Option<UnitProxy<'static>> {
        let path = self.manager.get_unit(name).await.ok()?;
        UnitProxy::builder(&self.connection)
            .path(path)
            .ok()?
            .build()
            .await
            .ok()
    }

    /// The state of a loaded unit
    async fn active_state(&self, name: &str) -> Option<String> {
        self.unit(name).await?.active_state().await.ok()
    }

    pub(crate) async fn set_environment(&self, vars: &[(String, String)]) -> zbus::Result<()> {
        let assignments: Vec<String> = vars
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let assignments: Vec<&str> = assignments.iter().map(String::as_str).collect();
        self.manager.set_environment(&assignments).await
    }

    pub(crate) async fn unset_environment(&self, names: &[&str]) -> zbus::Result<()> {
        self.manager.unset_environment(names).await
    }

    /// Starts a unit and waits for its job to finish
    pub(crate) async fn start_unit(
        &self,
        name: &str,
        mode: &str,
        timeout: Duration,
    ) -> Result<(), String> {
        self.run_job(self.manager.start_unit(name, mode), timeout)
            .await
            .map_err(|error| format!("could not start {name}: {error}"))
    }

    /// Moves a launched application into a scope of its own
    pub(crate) async fn start_app_scope(
        &self,
        app_id: &str,
        description: &str,
        pid: u32,
        timeout: Duration,
    ) -> Result<(), String> {
        let name = app_scope_name(app_id, pid);
        let pids = vec![pid];
        let after = vec![GRAPHICAL_SESSION_TARGET];
        let properties = [
            ("PIDs", Value::from(pids)),
            ("Description", Value::from(description)),
            ("Slice", Value::from("app.slice")),
            ("CollectMode", Value::from("inactive-or-failed")),
            // Logging out stops the graphical session, and with it the application
            ("PartOf", Value::from(after.clone())),
            ("After", Value::from(after)),
        ];
        let start = self
            .manager
            .start_transient_unit(&name, "fail", &properties, &[]);
        self.run_job(start, timeout)
            .await
            .map_err(|error| format!("could not start {name}: {error}"))
    }

    // Systemd says how the job ended with JobRemoved
    async fn run_job(
        &self,
        start: impl Future<Output = zbus::Result<OwnedObjectPath>>,
        timeout: Duration,
    ) -> Result<(), String> {
        // Listen before starting, so that a quick job is not missed
        let mut removed = self
            .manager
            .receive_job_removed()
            .await
            .map_err(|error| error.to_string())?;
        let job = start.await.map_err(|error| error.to_string())?;
        let wait = async {
            while let Some(signal) = removed.next().await {
                let Ok(args) = signal.args() else {
                    continue;
                };
                if *args.job() == *job {
                    return match *args.result() {
                        "done" => Ok(()),
                        result => Err(format!("the job ended with \"{result}\"")),
                    };
                }
            }
            Err("systemd went away".to_owned())
        };
        tokio::time::timeout(timeout, wait)
            .await
            .unwrap_or_else(|_| Err("timed out".into()))
    }

    /// Reports when a unit stops, until the returned future is dropped
    pub(crate) async fn wait_until_stopped(&self, name: &str) {
        let Some(unit) = self.unit(name).await else {
            eprintln!("Could not watch {name}: it is not loaded");
            return std::future::pending().await;
        };
        let mut changes = unit.receive_active_state_changed().await;
        while let Some(change) = changes.next().await {
            if let Ok(state) = change.get().await
                && (state == "inactive" || state == "failed")
            {
                return;
            }
        }
        std::future::pending().await
    }
}

/// Following systemd's naming for applications: app-<launcher>-<id>-<random>.scope
pub(crate) fn app_scope_name(app_id: &str, pid: u32) -> String {
    format!("app-fluo-{}-{pid}.scope", escape(app_id))
}

/// Escapes a string for a unit name, as systemd-escape does
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for (index, byte) in text.bytes().enumerate() {
        match byte {
            b'/' => escaped.push('-'),
            b'.' if index == 0 => escaped.push_str("\\x2e"),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b':' | b'_' | b'.' => {
                escaped.push(byte as char)
            }
            _ => escaped.push_str(&format!("\\x{byte:02x}")),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_like_systemd() {
        assert_eq!(escape("org.example.App"), "org.example.App");
        assert_eq!(escape("my-app"), "my\\x2dapp");
        assert_eq!(escape("a b/c"), "a\\x20b-c");
        assert_eq!(escape(".hidden"), "\\x2ehidden");
        assert_eq!(escape("è"), "\\xc3\\xa8");
    }

    #[test]
    fn names_scopes_after_the_application() {
        assert_eq!(
            app_scope_name("org.kde.dolphin", 42),
            "app-fluo-org.kde.dolphin-42.scope"
        );
        assert_eq!(
            app_scope_name("foot-server", 7),
            "app-fluo-foot\\x2dserver-7.scope"
        );
    }
}
