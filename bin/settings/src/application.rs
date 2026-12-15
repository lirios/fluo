// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `SettingsApp` QML singleton: what the window is asked to do, and what
//! QML cannot read by itself.

use core::pin::Pin;
use std::sync::{Mutex, mpsc::Receiver};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QString, QStringList, QUrl};

use crate::{dbus::Request, keyboard_layouts, locales, wallpapers};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;

        include!("fluo-settings/activation.h");
        #[rust_name = "set_activation_token"]
        fn fluoSetActivationToken(token: &QString);
    }

    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether D-Bus activation started the application
        #[qproperty(bool, service, READ, CONSTANT, FINAL)]
        #[qproperty(QString, version, READ, CONSTANT, FINAL)]
        // URLs of the installed wallpapers
        #[qproperty(QStringList, wallpapers, READ, CONSTANT, FINAL)]
        // Codes of the XKB layouts, sorted by name
        #[qproperty(
            QStringList,
            keyboard_layouts,
            cxx_name = "keyboardLayouts",
            READ,
            CONSTANT,
            FINAL
        )]
        type SettingsApp = super::SettingsAppRust;

        /// Show the window, and `module` unless it is empty
        #[qsignal]
        #[cxx_name = "activationRequested"]
        fn activation_requested(self: Pin<&mut SettingsApp>, module: QString);

        /// Start delivering requests, once `activationRequested` is connected
        #[qinvokable]
        fn start(self: Pin<&mut SettingsApp>);

        /// The UTF-8 locales installed on this system, such as `it_IT.UTF-8`
        #[qinvokable]
        #[cxx_name = "installedLocales"]
        fn installed_locales(self: &SettingsApp) -> QStringList;

        /// The locale that localed sets for the system, or nothing
        #[qinvokable]
        #[cxx_name = "systemLocale"]
        fn system_locale(self: &SettingsApp) -> QString;

        /// The name of a layout, or its code if XKB does not know it
        #[qinvokable]
        #[cxx_name = "keyboardLayoutName"]
        fn keyboard_layout_name(self: &SettingsApp, code: &QString) -> QString;
    }

    impl cxx_qt::Threading for SettingsApp {}
}

/// What `main` hands to the singleton, which QML creates
pub struct Startup {
    pub requests: Receiver<Request>,
    pub service: bool,
}

static STARTUP: Mutex<Option<Startup>> = Mutex::new(None);

pub fn set_startup(startup: Startup) {
    *STARTUP.lock().expect("nothing panics with the lock held") = Some(startup);
}

pub struct SettingsAppRust {
    service: bool,
    version: QString,
    wallpapers: QStringList,
    keyboard_layouts: QStringList,
    layouts: Vec<keyboard_layouts::Layout>,
    requests: Option<Receiver<Request>>,
}

impl Default for SettingsAppRust {
    fn default() -> Self {
        let startup = STARTUP
            .lock()
            .expect("nothing panics with the lock held")
            .take();
        let layouts = keyboard_layouts::load();
        Self {
            service: startup.as_ref().is_some_and(|startup| startup.service),
            version: QString::from(env!("CARGO_PKG_VERSION")),
            wallpapers: strings(wallpapers::find().iter().map(|path| {
                let path = QString::from(&*path.to_string_lossy());
                QUrl::from_local_file(&path).to_qstring()
            })),
            keyboard_layouts: strings(layouts.iter().map(|layout| QString::from(&layout.code))),
            layouts,
            requests: startup.map(|startup| startup.requests),
        }
    }
}

impl qobject::SettingsApp {
    fn start(mut self: Pin<&mut Self>) {
        let Some(requests) = self.as_mut().rust_mut().requests.take() else {
            return;
        };
        let thread = self.qt_thread();
        std::thread::spawn(move || {
            for request in requests {
                // Fails once this object is gone
                if thread.queue(move |app| app.deliver(request)).is_err() {
                    break;
                }
            }
        });
    }

    fn installed_locales(&self) -> QStringList {
        strings(locales::installed().iter().map(QString::from))
    }

    fn system_locale(&self) -> QString {
        QString::from(&locales::system())
    }

    fn keyboard_layout_name(&self, code: &QString) -> QString {
        let code = code.to_string();
        let layout = self
            .rust()
            .layouts
            .iter()
            .find(|layout| layout.code == code);
        QString::from(layout.map_or(&code, |layout| &layout.name))
    }

    fn deliver(self: Pin<&mut Self>, request: Request) {
        if let Some(token) = request.token {
            qobject::set_activation_token(&QString::from(&token));
        }
        self.activation_requested(QString::from(&request.module.unwrap_or_default()));
    }
}

fn strings(items: impl Iterator<Item = QString>) -> QStringList {
    let mut list = QList::<QString>::default();
    for item in items {
        list.append(item);
    }
    QStringList::from(&list)
}
