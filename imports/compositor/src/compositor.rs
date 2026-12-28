// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Compositor` QML singleton.

use core::pin::Pin;
use std::sync::{Arc, Mutex};

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use fluo_shell_client::{Event, Link};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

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
        /// The name of the output the user is at, where to show what is only
        /// shown once. Empty until the compositor says.
        #[qproperty(QString, active_output, cxx_name = "activeOutput", READ, NOTIFY, FINAL)]
        type Compositor = super::CompositorRust;

        /// The power button was pressed, and it is set to ask: show the power
        /// choices. The compositor suspends instead when the shell does not
        /// get to this, which is also why nothing here needs to answer.
        #[qsignal]
        #[cxx_name = "powerMenuRequested"]
        fn power_menu_requested(self: Pin<&mut Compositor>);

        /// The keys of a shortcut that the shell acts on were pressed or
        /// released. `name` is the key of the `io.liri.fluo.keybindings`
        /// settings, such as `lock-screen`, and `time` is in milliseconds.
        #[qsignal]
        fn shortcut(self: Pin<&mut Compositor>, name: QString, pressed: bool, time: u32);

        /// A brightness key set the screen to `value`, from 0 to 1.
        #[qsignal]
        #[cxx_name = "brightnessKeyPressed"]
        fn brightness_key_pressed(self: Pin<&mut Compositor>, value: f64);
    }

    impl cxx_qt::Initialize for Compositor {}
    impl cxx_qt::Threading for Compositor {}
}

#[derive(Default)]
pub struct CompositorRust {
    available: bool,
    active_output: QString,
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
                .queue(move |mut compositor| match event {
                    Event::PowerMenu { serial } => {
                        compositor.as_mut().power_menu_requested();
                        if let Some(link) = answer.lock().unwrap().as_ref() {
                            link.power_menu_shown(serial);
                        }
                    }
                    Event::Shortcut {
                        name,
                        pressed,
                        time,
                    } => compositor
                        .as_mut()
                        .shortcut(QString::from(&name), pressed, time),
                    Event::Brightness { percent } => compositor
                        .as_mut()
                        .brightness_key_pressed(f64::from(percent) / 100.0),
                    Event::ActiveOutput { name } => {
                        compositor.as_mut().rust_mut().active_output = QString::from(&name);
                        compositor.as_mut().active_output_changed();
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
