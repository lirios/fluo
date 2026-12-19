// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Computer` QML singleton.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant};
use fluo_power::{Action, Device, DeviceState, Event, PowerProfiles, Service};

use self::qobject::PowerSource;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    /// Where the power comes from
    #[qenum(Computer)]
    enum PowerSource {
        ACPower,
        BatteryPower,
    }

    extern "RustQt" {
        /// What this device can do and the state of its power supply.
        /// Capabilities and actions come from systemd-logind, power source,
        /// lid and batteries from UPower, and power profiles from
        /// `org.freedesktop.UPower.PowerProfiles`. A missing daemon is not an
        /// error: its capabilities are false.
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
        // Objects with `name`, `kind`, `percentage` (-1 when unknown),
        // `level` and `state`
        #[qproperty(QList_QVariant, batteries, READ, NOTIFY, FINAL)]
        #[qproperty(
            bool,
            power_profiles_available,
            cxx_name = "powerProfilesAvailable",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(
            QStringList,
            power_profiles,
            cxx_name = "powerProfiles",
            READ,
            NOTIFY,
            FINAL
        )]
        // The active profile. Writing asks for another one.
        #[qproperty(
            QString,
            power_profile,
            cxx_name = "powerProfile",
            READ,
            WRITE = set_power_profile,
            NOTIFY,
            FINAL
        )]
        // Why performance is lower than it should be, or empty
        #[qproperty(
            QString,
            performance_degraded,
            cxx_name = "performanceDegraded",
            READ,
            NOTIFY,
            FINAL
        )]
        type Computer = super::ComputerRust;

        #[cxx_name = "setPowerProfile"]
        fn set_power_profile(self: Pin<&mut Computer>, profile: QString);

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

        /// `action` is the method name: PowerOff, Reboot, Suspend, Hibernate,
        /// HybridSleep or SetPowerProfile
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
    batteries: QList<QVariant>,
    power_profiles_available: bool,
    power_profiles: QStringList,
    power_profile: QString,
    performance_degraded: QString,
    /// The batteries as last told, to see when they change
    devices: Vec<Device>,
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
            batteries: QList::default(),
            power_profiles_available: false,
            power_profiles: QStringList::default(),
            power_profile: QString::default(),
            performance_degraded: QString::default(),
            devices: Vec::new(),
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

/// What QML is told of a battery
#[derive(PartialEq)]
struct Battery {
    /// The model, or else the vendor, which may be empty too
    name: String,
    kind: &'static str,
    percentage: f64,
    level: &'static str,
    state: &'static str,
}

impl From<&Device> for Battery {
    fn from(device: &Device) -> Battery {
        let name = if device.model.is_empty() {
            &device.vendor
        } else {
            &device.model
        };
        Battery {
            name: name.clone(),
            kind: device.kind.nick(),
            percentage: device.percentage().map_or(-1.0, f64::round),
            level: device.battery_level.nick(),
            state: match device.state {
                DeviceState::Charging => "charging",
                DeviceState::Discharging => "discharging",
                DeviceState::FullyCharged => "full",
                DeviceState::Empty => "empty",
                DeviceState::PendingCharge => "not-charging",
                DeviceState::Unknown | DeviceState::PendingDischarge => "",
            },
        }
    }
}

impl Battery {
    /// An object with these as its properties
    fn variant(&self) -> QVariant {
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        let mut text = |key: &str, value: &str| {
            map.insert(QString::from(key), QVariant::from(&QString::from(value)));
        };
        text("name", &self.name);
        text("kind", self.kind);
        text("level", self.level);
        text("state", self.state);
        map.insert(
            QString::from("percentage"),
            QVariant::from(&self.percentage),
        );
        QVariant::from(&map)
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

    fn set_power_profile(self: Pin<&mut Self>, profile: QString) {
        if self.rust().power_profile == profile {
            return;
        }
        if self
            .rust()
            .service
            .as_ref()
            .is_some_and(|service| service.set_power_profile(profile.to_string()))
        {
            return;
        }
        self.request_failed(
            QString::from("SetPowerProfile"),
            QString::from("org.freedesktop.DBus.Error.ServiceUnknown"),
            QString::from("no power profiles service is available"),
        );
    }

    fn set_batteries(mut self: Pin<&mut Self>, devices: Vec<Device>) {
        // Only what QML sees of them counts
        let described: Vec<Battery> = devices.iter().map(Battery::from).collect();
        let before: Vec<Battery> = self.rust().devices.iter().map(Battery::from).collect();
        self.as_mut().rust_mut().devices = devices;
        if described == before {
            return;
        }
        let mut list = QList::<QVariant>::default();
        for battery in &described {
            list.append(battery.variant());
        }
        self.as_mut().rust_mut().batteries = list;
        self.batteries_changed();
    }

    fn set_profiles(mut self: Pin<&mut Self>, state: PowerProfiles) {
        let profiles: QStringList = state.profiles.iter().map(QString::from).collect();
        update!(self, power_profiles, profiles, power_profiles_changed);
        update!(
            self,
            power_profile,
            QString::from(&state.active),
            power_profile_changed
        );
        update!(
            self,
            performance_degraded,
            QString::from(&state.degraded),
            performance_degraded_changed
        );
        update!(
            self,
            power_profiles_available,
            state.available,
            power_profiles_available_changed
        );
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
            Event::Batteries(devices) => self.set_batteries(devices),
            Event::PowerProfiles(state) => self.set_profiles(state),
            Event::ProfileFailed { name, message } => self.request_failed(
                QString::from("SetPowerProfile"),
                QString::from(&name),
                QString::from(&message),
            ),
            Event::Failed(failure) => self.request_failed(
                QString::from(failure.action.name()),
                QString::from(&failure.name),
                QString::from(&failure.message),
            ),
        }
    }
}
