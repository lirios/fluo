// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `AuthorizedAction` QML type.

use core::pin::Pin;
use std::sync::Arc;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use fluo_polkit::{Event, Permission};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        /// Whether the program may do what a polkit action allows, such as
        /// managing the user accounts: a lock that `authorize()` opens. It is
        /// closed again when the authorization runs out or is revoked.
        #[qobject]
        #[qml_element]
        // The polkit action, such as org.freedesktop.accounts.user-administration
        #[qproperty(QString, action_id, cxx_name = "actionId", READ, WRITE = set_action_id, NOTIFY, FINAL)]
        #[qproperty(bool, authorized, READ, NOTIFY, FINAL)]
        // Whether the user is being asked to authenticate
        #[qproperty(bool, busy, READ, NOTIFY, FINAL)]
        // Why the last `authorize()` did not work, empty if it did or was dismissed
        #[qproperty(QString, error_message, cxx_name = "errorMessage", READ, NOTIFY, FINAL)]
        type AuthorizedAction = super::AuthorizedActionRust;

        #[cxx_name = "setActionId"]
        fn set_action_id(self: Pin<&mut AuthorizedAction>, action_id: QString);

        /// Asks the user to authenticate, which needs a polkit agent in the
        /// session. Nothing happens if the action is authorized already.
        #[qinvokable]
        fn authorize(self: Pin<&mut AuthorizedAction>);
    }

    impl cxx_qt::Initialize for AuthorizedAction {}
    impl cxx_qt::Threading for AuthorizedAction {}
}

#[derive(Default)]
pub struct AuthorizedActionRust {
    action_id: QString,
    authorized: bool,
    busy: bool,
    error_message: QString,
    permission: Option<Arc<Permission>>,
}

impl cxx_qt::Initialize for qobject::AuthorizedAction {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        // polkit is followed from a thread of its own, which stops once this
        // object is gone
        let permission =
            Permission::start(move |event| thread.queue(move |action| action.apply(event)).is_ok());
        self.as_mut().rust_mut().permission = Some(Arc::new(permission));
    }
}

impl qobject::AuthorizedAction {
    fn set_action_id(mut self: Pin<&mut Self>, action_id: QString) {
        if self.rust().action_id == action_id {
            return;
        }
        if let Some(permission) = &self.rust().permission {
            permission.set_action(&action_id.to_string());
        }
        self.as_mut().rust_mut().action_id = action_id;
        self.as_mut().action_id_changed();
    }

    fn authorize(mut self: Pin<&mut Self>) {
        self.as_mut().set_error_message_text(QString::default());
        let asked = self
            .rust()
            .permission
            .as_ref()
            .is_some_and(|permission| permission.authorize());
        if !asked {
            self.set_error_message_text(QString::from("fluo-polkit is not running"));
        }
    }

    fn set_error_message_text(mut self: Pin<&mut Self>, message: QString) {
        if self.rust().error_message != message {
            self.as_mut().rust_mut().error_message = message;
            self.as_mut().error_message_changed();
        }
    }

    /// Takes what polkit said, on the Qt thread
    fn apply(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Authorized(authorized) => {
                if self.rust().authorized != authorized {
                    self.as_mut().rust_mut().authorized = authorized;
                    self.as_mut().authorized_changed();
                }
            }
            Event::Asking(busy) => {
                if self.rust().busy != busy {
                    self.as_mut().rust_mut().busy = busy;
                    self.as_mut().busy_changed();
                }
            }
            Event::Failed(message) => self.set_error_message_text(QString::from(&message)),
        }
    }
}
