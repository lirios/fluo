// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Computer` QML singleton.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use fluo_power::{Action, Event, Service};

use self::qobject::PowerSource;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    /// Where the power comes from
    #[qenum(Computer)]
    enum PowerSource {
        ACPower,
        BatteryPower,
    }

    extern "RustQt" {
        /// What this device can do and the state of its power supply.
        /// Capabilities and actions come from systemd-logind, power source and
        /// lid from UPower. A missing daemon is not an error: its
        /// capabilities are false.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(
            bool,
            login1_available,
            cxx_name = "login1Available",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(
            bool,
            upower_available,
            cxx_name = "upowerAvailable",
            READ,
            NOTIFY,
            FINAL
        )]
        // True when the action is allowed, possibly after authenticating
        #[qproperty(bool, can_power_off, cxx_name = "canPowerOff", READ, NOTIFY, FINAL)]
        #[qproperty(bool, can_reboot, cxx_name = "canReboot", READ, NOTIFY, FINAL)]
        #[qproperty(bool, can_suspend, cxx_name = "canSuspend", READ, NOTIFY, FINAL)]
        #[qproperty(bool, can_hibernate, cxx_name = "canHibernate", READ, NOTIFY, FINAL)]
        #[qproperty(
            bool,
            can_hybrid_sleep,
            cxx_name = "canHybridSleep",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(
            PowerSource,
            power_source,
            cxx_name = "powerSource",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(bool, lid_present, cxx_name = "lidPresent", READ, NOTIFY, FINAL)]
        #[qproperty(bool, lid_closed, cxx_name = "lidClosed", READ, NOTIFY, FINAL)]
        type Computer = super::ComputerRust;

        /// Each of these emits `requestFailed` if the action is refused or fails
        #[qinvokable]
        #[cxx_name = "powerOff"]
        fn power_off(self: Pin<&mut Computer>);

        #[qinvokable]
        fn reboot(self: Pin<&mut Computer>);

        #[qinvokable]
        fn suspend(self: Pin<&mut Computer>);

        #[qinvokable]
        fn hibernate(self: Pin<&mut Computer>);

        #[qinvokable]
        #[cxx_name = "hybridSleep"]
        fn hybrid_sleep(self: Pin<&mut Computer>);

        /// Ask the daemons again, e.g. after the system policy changed
        #[qinvokable]
        fn refresh(self: Pin<&mut Computer>);

        /// `action` is the method name: PowerOff, Reboot, Suspend, Hibernate
        /// or HybridSleep
        #[qsignal]
        #[cxx_name = "requestFailed"]
        fn request_failed(
            self: Pin<&mut Computer>,
            action: QString,
            error_name: QString,
            error_message: QString,
        );
    }

    impl cxx_qt::Initialize for Computer {}
    impl cxx_qt::Threading for Computer {}
}

pub struct ComputerRust {
    login1_available: bool,
    upower_available: bool,
    can_power_off: bool,
    can_reboot: bool,
    can_suspend: bool,
    can_hibernate: bool,
    can_hybrid_sleep: bool,
    power_source: PowerSource,
    lid_present: bool,
    lid_closed: bool,
    service: Option<Service>,
}

impl Default for ComputerRust {
    fn default() -> Self {
        Self {
            login1_available: false,
            upower_available: false,
            can_power_off: false,
            can_reboot: false,
            can_suspend: false,
            can_hibernate: false,
            can_hybrid_sleep: false,
            power_source: PowerSource::ACPower,
            lid_present: false,
            lid_closed: false,
            service: None,
        }
    }
}

impl cxx_qt::Initialize for qobject::Computer {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        // The service reports from its own thread, and stops once this object is gone
        let service = Service::start(move |event| {
            thread.queue(move |computer| computer.apply(event)).is_ok()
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

impl qobject::Computer {
    fn power_off(self: Pin<&mut Self>) {
        self.trigger(Action::PowerOff);
    }

    fn reboot(self: Pin<&mut Self>) {
        self.trigger(Action::Reboot);
    }

    fn suspend(self: Pin<&mut Self>) {
        self.trigger(Action::Suspend);
    }

    fn hibernate(self: Pin<&mut Self>) {
        self.trigger(Action::Hibernate);
    }

    fn hybrid_sleep(self: Pin<&mut Self>) {
        self.trigger(Action::HybridSleep);
    }

    fn refresh(self: Pin<&mut Self>) {
        if let Some(service) = &self.rust().service {
            service.refresh();
        }
    }

    fn trigger(self: Pin<&mut Self>, action: Action) {
        if self
            .rust()
            .service
            .as_ref()
            .is_some_and(|service| service.trigger(action))
        {
            return;
        }
        // Nothing is running that could say why
        self.request_failed(
            QString::from(action.name()),
            QString::from("org.freedesktop.DBus.Error.ServiceUnknown"),
            QString::from("systemd-logind is not available"),
        );
    }

    /// Takes what the service found, on the Qt thread
    fn apply(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Login1(state) => {
                update!(
                    self,
                    login1_available,
                    state.available,
                    login1_available_changed
                );
                update!(
                    self,
                    can_power_off,
                    state.can(Action::PowerOff),
                    can_power_off_changed
                );
                update!(
                    self,
                    can_reboot,
                    state.can(Action::Reboot),
                    can_reboot_changed
                );
                update!(
                    self,
                    can_suspend,
                    state.can(Action::Suspend),
                    can_suspend_changed
                );
                update!(
                    self,
                    can_hibernate,
                    state.can(Action::Hibernate),
                    can_hibernate_changed
                );
                update!(
                    self,
                    can_hybrid_sleep,
                    state.can(Action::HybridSleep),
                    can_hybrid_sleep_changed
                );
            }
            Event::UPower(state) => {
                update!(
                    self,
                    upower_available,
                    state.available,
                    upower_available_changed
                );
                update!(
                    self,
                    power_source,
                    if state.on_battery {
                        PowerSource::BatteryPower
                    } else {
                        PowerSource::ACPower
                    },
                    power_source_changed
                );
                update!(self, lid_present, state.lid_present, lid_present_changed);
                update!(self, lid_closed, state.lid_closed, lid_closed_changed);
            }
            Event::Failed(failure) => self.request_failed(
                QString::from(failure.action.name()),
                QString::from(&failure.name),
                QString::from(&failure.message),
            ),
        }
    }
}
