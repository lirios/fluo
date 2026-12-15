// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.Application`, through which the running instance is asked
//! to show itself and to open a module.

use std::{collections::HashMap, sync::mpsc::Sender};

use zbus::{
    blocking::{Connection, connection::Builder},
    fdo, interface,
    zvariant::{OwnedValue, Value},
};

use crate::modules::MODULES;

pub const NAME: &str = "io.liri.Fluo.Settings";
pub const PATH: &str = "/io/liri/Fluo/Settings";
const INTERFACE: &str = "org.freedesktop.Application";
/// The action that takes the id of the module as its parameter
const OPEN_MODULE: &str = "open-module";

/// What a caller, or the command line, asks of the application
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// The module to open, or none to only show the window
    pub module: Option<String>,
    /// The token to raise the window with
    pub token: Option<String>,
}

/// This process's place among the instances
pub enum Instance {
    /// The one that owns the name, which the connection keeps
    Primary(Connection),
    /// Another one owns the name: forward to it through this connection
    Secondary(Connection),
}

/// Takes the name of the application on a bus, so that requests arrive in
/// `requests`
pub fn claim<'a>(
    bus: impl Fn() -> zbus::Result<Builder<'a>>,
    requests: Sender<Request>,
) -> zbus::Result<Instance> {
    // The object is served before the name is taken, so that no call is lost
    let connection = bus()?.serve_at(PATH, Application { requests })?.build()?;
    // Without DoNotQueue, a second instance would wait in line for the name
    match connection.request_name_with_flags(NAME, fdo::RequestNameFlags::DoNotQueue.into()) {
        Ok(_) => Ok(Instance::Primary(connection)),
        Err(zbus::Error::NameTaken) => Ok(Instance::Secondary(connection)),
        Err(error) => Err(error),
    }
}

/// Hands a request to the instance that owns the name
pub fn forward(connection: &Connection, request: &Request) -> zbus::Result<()> {
    let mut platform_data: HashMap<&str, Value> = HashMap::new();
    if let Some(token) = &request.token {
        platform_data.insert("activation-token", Value::from(token.as_str()));
        platform_data.insert("desktop-startup-id", Value::from(token.as_str()));
    }
    match &request.module {
        Some(module) => {
            let parameters = vec![Value::from(module.as_str())];
            connection.call_method(
                Some(NAME),
                PATH,
                Some(INTERFACE),
                "ActivateAction",
                &(OPEN_MODULE, parameters, platform_data),
            )?
        }
        None => connection.call_method(
            Some(NAME),
            PATH,
            Some(INTERFACE),
            "Activate",
            &(platform_data,),
        )?,
    };
    Ok(())
}

struct Application {
    requests: Sender<Request>,
}

impl Application {
    fn send(&self, module: Option<String>, platform_data: &HashMap<String, OwnedValue>) {
        let token = ["activation-token", "desktop-startup-id"]
            .iter()
            .find_map(|key| platform_data.get(*key))
            .and_then(|value| value.downcast_ref::<&str>().ok())
            .map(str::to_owned);
        // Only fails while the application quits
        let _ = self.requests.send(Request { module, token });
    }
}

#[interface(name = "org.freedesktop.Application")]
impl Application {
    fn activate(&self, platform_data: HashMap<String, OwnedValue>) {
        self.send(None, &platform_data);
    }

    /// The application opens no files: this only shows it
    fn open(&self, _uris: Vec<String>, platform_data: HashMap<String, OwnedValue>) {
        self.send(None, &platform_data);
    }

    /// `open-module` with the id of a module, or the id of a module itself,
    /// which is how the actions of the desktop file are called
    fn activate_action(
        &self,
        action_name: &str,
        parameter: Vec<OwnedValue>,
        platform_data: HashMap<String, OwnedValue>,
    ) -> fdo::Result<()> {
        let module = match (action_name, parameter.as_slice()) {
            (OPEN_MODULE, [id]) => id
                .downcast_ref::<&str>()
                .map_err(|_| fdo::Error::InvalidArgs(format!("{OPEN_MODULE} takes a module id")))?,
            (OPEN_MODULE, _) => {
                return Err(fdo::Error::InvalidArgs(format!(
                    "{OPEN_MODULE} takes a module id"
                )));
            }
            (id, []) => id,
            (id, _) => {
                return Err(fdo::Error::InvalidArgs(format!("{id} takes no parameter")));
            }
        };
        if !MODULES.contains(&module) {
            return Err(fdo::Error::InvalidArgs(format!(
                "there is no module {module}"
            )));
        }
        self.send(Some(module.to_owned()), &platform_data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        sync::mpsc,
        time::Duration,
    };

    use super::*;

    /// A dbus-daemon of its own
    struct Bus {
        child: Child,
        address: String,
    }

    impl Bus {
        /// None when dbus-daemon is not installed
        fn start() -> Option<Bus> {
            let mut child = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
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

        fn builder(&self) -> zbus::Result<Builder<'_>> {
            Builder::address(self.address.as_str())
        }
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn request(module: Option<&str>, token: Option<&str>) -> Request {
        Request {
            module: module.map(str::to_owned),
            token: token.map(str::to_owned),
        }
    }

    #[test]
    fn second_instance_forwards_to_the_first() {
        let Some(bus) = Bus::start() else {
            eprintln!("skipped: no dbus-daemon");
            return;
        };
        let (sender, requests) = mpsc::channel();
        let Instance::Primary(_first) = claim(|| bus.builder(), sender).unwrap() else {
            panic!("the name was taken");
        };
        let (sender, _ignored) = mpsc::channel();
        let Instance::Secondary(second) = claim(|| bus.builder(), sender).unwrap() else {
            panic!("the name was taken twice");
        };

        for expected in [
            request(Some("power"), Some("token")),
            request(None, None),
            request(None, Some("other")),
        ] {
            forward(&second, &expected).unwrap();
            let got = requests.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(got, expected);
        }
    }

    #[test]
    fn actions_of_the_desktop_file_open_modules() {
        let Some(bus) = Bus::start() else {
            eprintln!("skipped: no dbus-daemon");
            return;
        };
        let (sender, requests) = mpsc::channel();
        let Instance::Primary(_first) = claim(|| bus.builder(), sender).unwrap() else {
            panic!("the name was taken");
        };
        let client = bus.builder().unwrap().build().unwrap();
        let call = |action: &str, parameter: Vec<Value>| {
            client.call_method(
                Some(NAME),
                PATH,
                Some(INTERFACE),
                "ActivateAction",
                &(action, parameter, HashMap::<&str, Value>::new()),
            )
        };

        call("about", Vec::new()).unwrap();
        let got = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(got, request(Some("about"), None));

        assert!(call("nothing", Vec::new()).is_err());
        assert!(call(OPEN_MODULE, Vec::new()).is_err());
        assert!(call(OPEN_MODULE, vec![Value::from("nothing")]).is_err());
        assert!(call(OPEN_MODULE, vec![Value::from(1)]).is_err());
        assert!(requests.try_recv().is_err());
    }
}
