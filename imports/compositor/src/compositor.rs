// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Compositor` QML singleton.

use core::pin::Pin;
use std::sync::{Arc, Mutex};

use cxx_qt::{CxxQtType, Threading};
use fluo_shell_client::{Event, Link};

#[cxx_qt::bridge]
pub mod qobject {
    extern "RustQt" {
        /// The shell's private link to the compositor, which asks it for the
        /// user interface that only the shell has.
        ///
        /// It is only there on a login that Fluo's compositor started:
        /// without it, `available` is false and nothing is ever asked.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        type Compositor = super::CompositorRust;

        /// The power button was pressed, and it is set to ask: show the power
        /// choices. The compositor suspends instead when the shell does not
        /// get to this, which is also why nothing here needs to answer.
        #[qsignal]
        #[cxx_name = "powerMenuRequested"]
        fn power_menu_requested(self: Pin<&mut Compositor>);
    }

    impl cxx_qt::Initialize for Compositor {}
    impl cxx_qt::Threading for Compositor {}
}

#[derive(Default)]
pub struct CompositorRust {
    available: bool,
    link: Option<Arc<Link>>,
}

impl cxx_qt::Initialize for qobject::Compositor {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        // The thread that reads needs the link to answer, which exists once it
        // started: it is passed along when it is known
        let shared: Arc<Mutex<Option<Arc<Link>>>> = Arc::default();
        let answer = Arc::clone(&shared);
        let link = Link::connect_from_environment(move |event| {
            let answer = Arc::clone(&answer);
            // Qt's thread shows it, and then answers: an answer says that the
            // user interface is not stuck
            thread
                .queue(move |mut compositor| {
                    let Event::PowerMenu { serial } = event;
                    compositor.as_mut().power_menu_requested();
                    if let Some(link) = answer.lock().unwrap().as_ref() {
                        link.power_menu_shown(serial);
                    }
                })
                .is_ok()
        });
        match link {
            Some(Ok(link)) => {
                let link = Arc::new(link);
                *shared.lock().unwrap() = Some(Arc::clone(&link));
                self.as_mut().rust_mut().link = Some(link);
                self.as_mut().rust_mut().available = true;
                self.as_mut().available_changed();
            }
            Some(Err(error)) => {
                eprintln!("Could not connect to the compositor: {error}");
            }
            None => {}
        }
    }
}
