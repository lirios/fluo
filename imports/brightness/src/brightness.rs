// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Brightness` QML singleton.

use core::pin::Pin;
use std::path::Path;

use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QStringList};
use fluo_backlight::SYSFS_BACKLIGHT;
use fluo_backlight::tracker::{Changes, Tracker};
use fluo_logind::brightness::Writer;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
    }

    extern "RustQt" {
        /// Backlight devices and their brightness. Devices are the entries of
        /// `/sys/class/backlight` and brightness values are normalized between
        /// 0 and 1. Changes are written through logind, so no special
        /// permissions are needed. The kernel does not notify changes made by
        /// others: call `refresh()`.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Names of the available backlight devices
        #[qproperty(QStringList, devices, READ, NOTIFY, FINAL)]
        // Device used by available, maximum and value; the preferred one by default
        #[qproperty(QString, device, READ, WRITE = set_device, NOTIFY, FINAL)]
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        #[qproperty(i32, maximum, READ, NOTIFY, FINAL)]
        // Normalized brightness (0 to 1) of the current device
        #[qproperty(f64, value, READ, WRITE = set_value, NOTIFY, FINAL)]
        type Brightness = super::BrightnessRust;

        #[cxx_name = "setDevice"]
        fn set_device(self: Pin<&mut Brightness>, device: QString);

        #[cxx_name = "setValue"]
        fn set_value(self: Pin<&mut Brightness>, value: f64);

        /// Normalized brightness of a device, 0 if unknown
        #[qinvokable]
        #[cxx_name = "brightness"]
        fn brightness_of(self: &Brightness, device: &QString) -> f64;

        /// Raw maximum brightness of a device, 0 if unknown
        #[qinvokable]
        #[cxx_name = "maximumBrightness"]
        fn maximum_brightness(self: &Brightness, device: &QString) -> i32;

        #[qinvokable]
        #[cxx_name = "setBrightness"]
        fn set_brightness(self: Pin<&mut Brightness>, device: &QString, value: f64);

        /// Read devices and brightness again from the system
        #[qinvokable]
        fn refresh(self: Pin<&mut Brightness>);

        #[qsignal]
        #[cxx_name = "brightnessChanged"]
        fn brightness_changed(self: Pin<&mut Brightness>, device: QString);
    }

    impl cxx_qt::Initialize for Brightness {}
}

#[derive(Default)]
pub struct BrightnessRust {
    devices: QStringList,
    device: QString,
    available: bool,
    maximum: i32,
    value: f64,
    tracker: Tracker,
    /// Connected on the first write, so a missing system bus costs nothing
    writer: Option<Writer>,
}

impl cxx_qt::Initialize for qobject::Brightness {
    fn initialize(self: Pin<&mut Self>) {
        self.refresh();
    }
}

impl qobject::Brightness {
    fn brightness_of(&self, device: &QString) -> f64 {
        self.rust().tracker.normalized(&device.to_string())
    }

    fn maximum_brightness(&self, device: &QString) -> i32 {
        i32::try_from(self.rust().tracker.maximum(&device.to_string())).unwrap_or(i32::MAX)
    }

    fn set_device(mut self: Pin<&mut Self>, device: QString) {
        if self.as_mut().rust_mut().tracker.select(&device.to_string()) {
            self.as_mut().rust_mut().device = device;
            self.as_mut().device_changed();
            self.update_current();
        }
    }

    fn set_value(self: Pin<&mut Self>, value: f64) {
        let device = self.rust().tracker.selected().to_owned();
        self.write(&device, value);
    }

    fn set_brightness(self: Pin<&mut Self>, device: &QString, value: f64) {
        self.write(&device.to_string(), value);
    }

    fn refresh(mut self: Pin<&mut Self>) {
        let changes = self
            .as_mut()
            .rust_mut()
            .tracker
            .refresh(Path::new(SYSFS_BACKLIGHT));
        self.announce(changes);
    }

    /// Takes a value for a device and writes it, unless there is nothing to write
    fn write(mut self: Pin<&mut Self>, device: &str, value: f64) {
        let Some(write) = self.as_mut().rust_mut().tracker.set(device, value) else {
            return;
        };

        if self.rust().writer.is_none() {
            match Writer::system() {
                Ok(writer) => self.as_mut().rust_mut().writer = Some(writer),
                Err(error) => eprintln!("fluo-brightness: cannot reach logind: {error}"),
            }
        }
        if let Some(writer) = &self.rust().writer
            && let Err(error) = writer.set_backlight(device, write.raw)
        {
            eprintln!("fluo-brightness: cannot write {device}: {error}");
        }

        if write.changed {
            self.as_mut().brightness_changed(QString::from(device));
            self.update_current();
        }
    }

    /// Emits what a refresh changed
    fn announce(mut self: Pin<&mut Self>, changes: Changes) {
        if changes.devices {
            let names: QStringList = self.rust().tracker.names().map(QString::from).collect();
            self.as_mut().rust_mut().devices = names;
            self.as_mut().devices_changed();
        }
        if changes.device {
            let device = QString::from(self.rust().tracker.selected());
            self.as_mut().rust_mut().device = device;
            self.as_mut().device_changed();
        }
        for name in changes.brightness {
            self.as_mut().brightness_changed(QString::from(&name));
        }
        self.update_current();
    }

    /// Brings `available`, `maximum` and `value` up to date with the current device
    fn update_current(mut self: Pin<&mut Self>) {
        let (maximum, value) = {
            let tracker = &self.rust().tracker;
            let device = tracker.selected();
            (
                i32::try_from(tracker.maximum(device)).unwrap_or(i32::MAX),
                tracker.normalized(device),
            )
        };

        if self.rust().maximum != maximum {
            self.as_mut().rust_mut().maximum = maximum;
            self.as_mut().maximum_changed();
        }
        if self.rust().available != (maximum > 0) {
            self.as_mut().rust_mut().available = maximum > 0;
            self.as_mut().available_changed();
        }
        if self.rust().value != value {
            self.as_mut().rust_mut().value = value;
            self.as_mut().value_changed();
        }
    }
}
