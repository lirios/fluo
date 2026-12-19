// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Usb`, version 1: asks which of the USB devices
//! an application may use, in a dialog of the shell's. xdg-desktop-portal
//! finds the devices and opens them.

use fluo_dialogs::{AccessRequest, Choice, ENDED, GRANTED, USB};
use zbus::{
    Connection, ObjectServer, interface,
    message::Header,
    zvariant::{ObjectPath, OwnedValue, Value},
};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, SUCCESS},
    shell::Shell,
};

/// The `response` of a request: the user refused it
const CANCELLED: u32 = 1;

/// An ID, what is known about the device, and how it is to be opened
type Device = (String, Options, Options);

pub(crate) struct Usb {
    shell: Shell,
}

impl Usb {
    pub(crate) fn new(shell: Shell) -> Self {
        Self { shell }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Usb")]
impl Usb {
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn acquire_devices(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        _parent_window: &str,
        app_id: String,
        devices: Vec<Device>,
        _options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        if devices.is_empty() {
            return Ok((SUCCESS, results(Vec::new())?));
        }
        let request = AccessRequest {
            app_id,
            kind: USB.to_owned(),
            choices: devices
                .iter()
                .map(|(id, info, _)| Choice {
                    id: id.clone(),
                    label: label(info).unwrap_or_else(|| id.clone()),
                    options: Vec::new(),
                    selected: "true".to_owned(),
                })
                .collect(),
            ..AccessRequest::default()
        };

        let id = self.shell.next_id();
        let asked = self.shell.dialogs().access_dialog(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await?;
        let Some((response, selected)) = answer else {
            return Ok((OTHER, Options::new()));
        };
        if response != GRANTED {
            return Ok((response.min(ENDED), Options::new()));
        }
        let granted: Vec<(String, Options)> = devices
            .into_iter()
            .filter(|(id, _, _)| {
                selected
                    .iter()
                    .any(|(picked, value)| picked == id && value == "true")
            })
            .map(|(id, _, access)| (id, access))
            .collect();
        if granted.is_empty() {
            return Ok((CANCELLED, Options::new()));
        }
        Ok((SUCCESS, results(granted)?))
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }
}

/// The `results` of the devices the application gets, `a(sa{sv})`
fn results(devices: Vec<(String, Options)>) -> Result<Options, Error> {
    let devices = OwnedValue::try_from(Value::new(devices))
        .map_err(|error| Error::Failed(error.to_string()))?;
    Ok(Options::from([("devices".to_owned(), devices)]))
}

/// The vendor and the model of a device, from its udev properties
fn label(info: &Options) -> Option<String> {
    let Some(Value::Dict(properties)) = info.value("properties") else {
        return None;
    };
    // The names in the hardware database read better than the device's own,
    // which udev writes without spaces
    let name = |database, own| {
        properties
            .string(database)
            .map(str::to_owned)
            .or_else(|| properties.string(own).map(|name| name.replace('_', " ")))
    };
    let vendor = name("ID_VENDOR_FROM_DATABASE", "ID_VENDOR");
    let model = name("ID_MODEL_FROM_DATABASE", "ID_MODEL");
    let name = [vendor, model]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    (!name.is_empty()).then_some(name)
}
