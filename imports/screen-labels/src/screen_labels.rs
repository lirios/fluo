// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `ScreenLabels` QML singleton, for the shell, and the
//! `ScreenLabelsRequest` QML type, for the programs that ask it.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use fluo_screen_labels::{Request, Service};

#[cxx_qt::bridge]
pub mod qobject {
    extern "RustQt" {
        /// Whether to show the names of the screens on them. Only the shell
        /// uses it: the first use makes the program the one that is asked.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether a program wants the labels
        #[qproperty(bool, wanted, READ, NOTIFY, FINAL)]
        type ScreenLabels = super::ScreenLabelsRust;
    }

    extern "RustQt" {
        /// Asks the shell to show the names of the screens on them, for as long
        /// as it exists and is `active`. Nothing happens without Fluo's shell.
        #[qobject]
        #[qml_element]
        #[qproperty(bool, active, READ, WRITE = set_active, NOTIFY, FINAL)]
        type ScreenLabelsRequest = super::ScreenLabelsRequestRust;

        #[cxx_name = "setActive"]
        fn set_active(self: Pin<&mut ScreenLabelsRequest>, active: bool);
    }

    impl cxx_qt::Initialize for ScreenLabels {}
    impl cxx_qt::Threading for ScreenLabels {}
}

#[derive(Default)]
pub struct ScreenLabelsRust {
    wanted: bool,
    service: Option<Service>,
}

impl cxx_qt::Initialize for qobject::ScreenLabels {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        let service = Service::start(move |wanted| {
            // Only fails once this object is gone
            let _ = thread.queue(move |mut labels| {
                labels.as_mut().rust_mut().wanted = wanted;
                labels.as_mut().wanted_changed();
            });
        });
        self.as_mut().rust_mut().service = Some(service);
    }
}

pub struct ScreenLabelsRequestRust {
    active: bool,
    request: Request,
}

impl Default for ScreenLabelsRequestRust {
    fn default() -> Self {
        Self {
            active: false,
            request: Request::start(),
        }
    }
}

impl qobject::ScreenLabelsRequest {
    fn set_active(mut self: Pin<&mut Self>, active: bool) {
        if self.rust().active == active {
            return;
        }
        self.rust().request.set_active(active);
        self.as_mut().rust_mut().active = active;
        self.as_mut().active_changed();
    }
}
