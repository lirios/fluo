// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Session` QML singleton.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QString, QStringList};
use fluo_session_client::{Event, Service};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    extern "RustQt" {
        /// The shell's side of the session: logging out and starting
        /// applications through fluo-session, and locking with logind.
        ///
        /// The logind part follows the login session named by
        /// `XDG_SESSION_ID`. A nested session has none, and then nothing comes
        /// from logind.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether fluo-session runs, and takes logout and launch requests
        #[qproperty(bool, can_logout, cxx_name = "canLogout", READ, NOTIFY, FINAL)]
        #[qproperty(bool, can_launch, cxx_name = "canLaunch", READ, NOTIFY, FINAL)]
        // Whether the login session was found in logind
        #[qproperty(
            bool,
            login_available,
            cxx_name = "loginAvailable",
            READ,
            NOTIFY,
            FINAL
        )]
        // Whether the screen is locked, for logind and its clients; the lock
        // screen sets it once the compositor confirms the lock
        #[qproperty(
            bool,
            locked_hint,
            cxx_name = "lockedHint",
            READ,
            WRITE = set_locked_hint,
            NOTIFY,
            FINAL
        )]
        type Session = super::SessionRust;

        #[cxx_name = "setLockedHint"]
        fn set_locked_hint(self: Pin<&mut Session>, locked: bool);

        #[qinvokable]
        fn logout(self: Pin<&mut Session>);

        /// `app_id` is a desktop file ID, with or without `.desktop`
        #[qinvokable]
        #[cxx_name = "launchApplication"]
        fn launch_application(self: Pin<&mut Session>, app_id: &QString, uris: &QStringList);

        #[qinvokable]
        #[cxx_name = "launchApplication"]
        fn launch_application_alone(self: Pin<&mut Session>, app_id: &QString);

        #[qinvokable]
        #[cxx_name = "launchAction"]
        fn launch_action(self: Pin<&mut Session>, app_id: &QString, action_id: &QString);

        /// From logind, as asked by loginctl or ScreenSaver.Lock, and before
        /// the system sleeps
        #[qsignal]
        #[cxx_name = "lockRequested"]
        fn lock_requested(self: Pin<&mut Session>);

        /// From logind, which checks with polkit who may ask
        #[qsignal]
        #[cxx_name = "unlockRequested"]
        fn unlock_requested(self: Pin<&mut Session>);

        #[qsignal]
        #[cxx_name = "launchFailed"]
        fn launch_failed(self: Pin<&mut Session>, app_id: QString, message: QString);
    }

    impl cxx_qt::Initialize for Session {}
    impl cxx_qt::Threading for Session {}
}

#[derive(Default)]
pub struct SessionRust {
    can_logout: bool,
    can_launch: bool,
    login_available: bool,
    locked_hint: bool,
    service: Option<Service>,
}

impl cxx_qt::Initialize for qobject::Session {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        let session_id = std::env::var("XDG_SESSION_ID")
            .ok()
            .filter(|id| !id.is_empty());
        // The service reports from its own thread, and stops once this object is gone
        let service = Service::start(session_id, move |event| {
            thread.queue(move |session| session.apply(event)).is_ok()
        });
        self.as_mut().rust_mut().service = Some(service);
    }
}

/// Sets a field and emits its signal, when it differs
macro_rules! update {
    ($self:ident, $field:ident, $value:expr, $changed:ident) => {{
        let value = $value;
        if $self.rust().$field != value {
            $self.as_mut().rust_mut().$field = value;
            $self.as_mut().$changed();
        }
    }};
}

impl qobject::Session {
    fn set_locked_hint(mut self: Pin<&mut Self>, locked: bool) {
        update!(self, locked_hint, locked, locked_hint_changed);
        if let Some(service) = &self.rust().service {
            service.set_locked_hint(locked);
        }
    }

    fn logout(self: Pin<&mut Self>) {
        if let Some(service) = &self.rust().service {
            service.logout();
        }
    }

    fn launch_application(self: Pin<&mut Self>, app_id: &QString, uris: &QStringList) {
        let uris: Vec<String> = uris.iter().map(ToString::to_string).collect();
        self.launch(app_id, |service, app_id| {
            service.launch_application(app_id, &uris)
        });
    }

    fn launch_application_alone(self: Pin<&mut Self>, app_id: &QString) {
        self.launch(app_id, |service, app_id| {
            service.launch_application(app_id, &[])
        });
    }

    fn launch_action(self: Pin<&mut Self>, app_id: &QString, action_id: &QString) {
        let action = action_id.to_string();
        self.launch(app_id, |service, app_id| {
            service.launch_action(app_id, &action)
        });
    }

    /// Asks for a launch, and says so if there is nothing to ask
    fn launch(self: Pin<&mut Self>, app_id: &QString, ask: impl FnOnce(&Service, &str) -> bool) {
        let id = app_id.to_string();
        if self
            .rust()
            .service
            .as_ref()
            .is_some_and(|service| ask(service, &id))
        {
            return;
        }
        self.launch_failed(
            QString::from(&id),
            QString::from("fluo-session is not running"),
        );
    }

    /// Takes what the service found, on the Qt thread
    fn apply(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::CanLogout(value) => update!(self, can_logout, value, can_logout_changed),
            Event::CanLaunch(value) => update!(self, can_launch, value, can_launch_changed),
            Event::LoginAvailable(value) => {
                update!(self, login_available, value, login_available_changed)
            }
            Event::LockRequested => self.lock_requested(),
            Event::UnlockRequested => self.unlock_requested(),
            Event::LaunchFailed { app_id, message } => {
                self.launch_failed(QString::from(&app_id), QString::from(&message))
            }
        }
    }
}
