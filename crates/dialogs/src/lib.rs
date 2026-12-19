// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dialogs that the shell shows for the portal, over a private D-Bus
//! service on the session bus. See docs/architecture/portal.md.
//!
//! The portal calls it through [`DialogsProxy`]. The shell serves it with
//! [`Service`], which hands the requests to the user interface one at a time,
//! and takes back what the user answered. A call stays pending until then, so
//! that a shell that goes away fails it.

mod queue;
mod service;

use std::{fs, os::unix::fs::MetadataExt, path::Path};

use serde::{Deserialize, Serialize};
use zbus::zvariant::{OwnedValue, Type, Value};

pub use service::{Event, Service};

/// The bus name of the shell's service, which is also its interface
pub const NAME: &str = "io.liri.Fluo.Dialogs";
pub const PATH: &str = "/io/liri/Fluo/Dialogs";
/// Only the connection that owns this name may call the service
pub const PORTAL_NAME: &str = "org.freedesktop.impl.portal.desktop.fluo";

/// Whether the process `pid` runs the file at `program`. It compares inodes, as
/// the path a process shows is the one in its own mount namespace.
pub fn runs(pid: u32, program: &Path) -> bool {
    let file = |path: &Path| fs::metadata(path).map(|m| (m.dev(), m.ino())).ok();
    let running = file(Path::new(&format!("/proc/{pid}/exe")));
    running.is_some() && running == file(program)
}

/// The user allowed it
pub const GRANTED: u32 = 0;
/// The user refused, or dismissed the dialog
pub const DENIED: u32 = 1;
/// The dialog ended for any other reason
pub const ENDED: u32 = 2;

/// One of the things a dialog lets the user choose, as the portals pass them:
/// `(ssa(ss)s)`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, Value, OwnedValue)]
pub struct Choice {
    pub id: String,
    pub label: String,
    /// IDs and labels to pick from. Without any, the choice is yes or no.
    pub options: Vec<(String, String)>,
    /// The ID of an option, or `true` or `false` for a yes or no choice
    pub selected: String,
}

impl Choice {
    /// `value` if the choice has it, and otherwise what it has selected
    pub(crate) fn pick(&self, value: Option<&str>) -> String {
        value
            .into_iter()
            .chain([self.selected.as_str()])
            .find(|value| self.accepts(value))
            .map(str::to_owned)
            .unwrap_or_else(|| match self.options.first() {
                Some((id, _)) => id.clone(),
                None => "false".to_owned(),
            })
    }

    fn accepts(&self, value: &str) -> bool {
        if self.options.is_empty() {
            matches!(value, "true" | "false")
        } else {
            self.options.iter().any(|(id, _)| id == value)
        }
    }
}

/// The `kind` of a request for the user's details: its subject is their name,
/// its image their picture, and its body why the application wants them
pub const ACCOUNT: &str = "account";
/// The `kind` of a request about an application that runs without a window: its
/// subject is the application's name, and its one choice has the options
/// `allow` and `forbid`, which the shell labels
pub const BACKGROUND: &str = "background";
/// The `kind` of a request for USB devices: its choices are the devices
pub const USB: &str = "usb";
/// The `kind` of a request to change the wallpaper: its image is the new one
pub const WALLPAPER: &str = "wallpaper";

/// A question with an allow and a deny answer. Every text may come from an
/// application: it must be shown as plain text.
///
/// The portal's Access interface gives the texts. For the other questions
/// `kind` says which it is, and the shell writes the title and the text itself,
/// so that they are translated.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AccessRequest {
    pub app_id: String,
    /// Empty, or one of [`ACCOUNT`], [`BACKGROUND`], [`USB`] and [`WALLPAPER`]
    pub kind: String,
    /// What a question with a kind is about, or empty
    pub subject: String,
    /// The `file:` URI of a picture to show, or empty
    pub image: String,
    pub title: String,
    pub subtitle: String,
    pub body: String,
    /// Empty for the default label
    pub deny_label: String,
    /// Empty for the default label
    pub grant_label: String,
    /// An icon name, or empty
    pub icon: String,
    pub choices: Vec<Choice>,
}

/// The `response`, one of [`GRANTED`], [`DENIED`] and [`ENDED`], and the
/// selected value of each choice when granted
pub type Answer = (u32, Vec<(String, String)>);

/// The applications to pick one from, to open something with
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AppChooserRequest {
    pub app_id: String,
    /// Desktop file IDs, without `.desktop`
    pub choices: Vec<String>,
    /// The one picked the last time, or empty
    pub last_choice: String,
    /// What is opened, or empty
    pub uri: String,
    /// The base name of the file that is opened, or empty
    pub filename: String,
}

/// The `response`, one of [`GRANTED`], [`DENIED`] and [`ENDED`], and the
/// picked application when granted
pub type AppChoice = (u32, String);

/// A launcher that an application wants to install, for the user to confirm
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LauncherRequest {
    pub app_id: String,
    /// The name it is proposed under
    pub name: String,
    /// The `file:` URI of its icon, or empty
    pub icon: String,
    /// What a web application opens, or empty for any other launcher
    pub address: String,
    pub editable_name: bool,
}

/// The `response`, one of [`GRANTED`], [`DENIED`] and [`ENDED`], and the name
/// of the launcher when granted
pub type LauncherAnswer = (u32, String);

/// Something to ask the user
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Access(AccessRequest),
    AppChooser(AppChooserRequest),
    Launcher(LauncherRequest),
}

impl From<LauncherRequest> for Request {
    fn from(request: LauncherRequest) -> Self {
        Request::Launcher(request)
    }
}

impl From<AccessRequest> for Request {
    fn from(request: AccessRequest) -> Self {
        Request::Access(request)
    }
}

impl From<AppChooserRequest> for Request {
    fn from(request: AppChooserRequest) -> Self {
        Request::AppChooser(request)
    }
}

/// The portal's side of the service. `id` is the caller's to choose, and names
/// the request until it is answered: it must not be used again.
#[zbus::proxy(
    interface = "io.liri.Fluo.Dialogs",
    default_service = "io.liri.Fluo.Dialogs",
    default_path = "/io/liri/Fluo/Dialogs",
    gen_blocking = false
)]
pub trait Dialogs {
    /// Returns once the user answered, or the request ended
    fn access_dialog(&self, id: u32, request: &AccessRequest) -> zbus::Result<Answer>;

    /// Returns once the user picked an application, or the request ended
    fn choose_application(&self, id: u32, request: &AppChooserRequest) -> zbus::Result<AppChoice>;

    /// Returns once the user confirmed or refused the launcher
    fn install_launcher(&self, id: u32, request: &LauncherRequest) -> zbus::Result<LauncherAnswer>;

    /// Offers other applications in the dialog of a request
    fn update_choices(&self, id: u32, choices: &[String]) -> zbus::Result<()>;

    /// Takes down the dialog of a request, which ends it
    fn close(&self, id: u32) -> zbus::Result<()>;
}
