// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sets up the mice and touchpads that libinput finds as the settings say.

use smithay::reexports::input::{Device, DeviceCapability, ScrollMethod, SendEventsMode};

use crate::peripherals::{Pointer, Pointers, Touchpad};

/// The devices libinput has, to set them up again when the settings change.
pub(super) struct Devices {
    devices: Vec<Device>,
    /// Without them, devices keep the defaults of libinput
    settings: Option<Pointers>,
}

impl Devices {
    pub(super) fn new(settings: Option<Pointers>) -> Self {
        Self {
            devices: Vec::new(),
            settings,
        }
    }

    pub(super) fn add(&mut self, mut device: Device) {
        if let Some(settings) = &self.settings {
            set_up(&mut device, settings);
        }
        self.devices.push(device);
    }

    pub(super) fn remove(&mut self, device: &Device) {
        self.devices.retain(|other| other != device);
    }

    pub(super) fn apply(&mut self, settings: Pointers) {
        self.settings = Some(settings);
        for device in &mut self.devices {
            set_up(device, &settings);
        }
    }
}

/// Every value is set, not only those that differ from libinput's defaults, so
/// that a setting going back to its default is applied too. What a device
/// lacks is skipped. Touchscreens and tablets are left alone.
fn set_up(device: &mut Device, settings: &Pointers) {
    // Only touchpads can be tapped
    if device.config_tap_finger_count() > 0 {
        set_up_touchpad(device, &settings.touchpad);
    } else if device.has_capability(DeviceCapability::Pointer) {
        set_up_pointer(device, &settings.mouse);
    }
}

// libinput refuses what a device cannot do, which is asked first where it can
// be: the results say nothing more.
fn set_up_pointer(device: &mut Device, settings: &Pointer) {
    if !device.config_accel_profiles().is_empty()
        && let Some(profile) = settings
            .accel_profile
            .or_else(|| device.config_accel_default_profile())
    {
        let _ = device.config_accel_set_profile(profile);
    }
    // After the profile, whose speed it is
    if device.config_accel_is_available() {
        let _ = device.config_accel_set_speed(settings.speed);
    }
    if device.config_scroll_has_natural_scroll() {
        let _ = device.config_scroll_set_natural_scroll_enabled(settings.natural_scroll);
    }
    if device.config_left_handed_is_available() {
        let _ = device.config_left_handed_set(settings.left_handed);
    }
    if device.config_middle_emulation_is_available() {
        let _ = device.config_middle_emulation_set_enabled(settings.middle_emulation);
    }
}

fn set_up_touchpad(device: &mut Device, settings: &Touchpad) {
    set_up_pointer(device, &settings.pointer);
    let send_events = if device
        .config_send_events_modes()
        .contains(settings.send_events)
    {
        settings.send_events
    } else {
        SendEventsMode::ENABLED
    };
    let _ = device.config_send_events_set_mode(send_events);
    let _ = device.config_tap_set_enabled(settings.tap);
    let _ = device.config_tap_set_drag_enabled(settings.tap_drag);
    let _ = device.config_tap_set_drag_lock_enabled(settings.tap_drag_lock);
    if let Some(map) = settings
        .tap_button_map
        .or_else(|| device.config_tap_default_button_map())
    {
        let _ = device.config_tap_set_button_map(map);
    }
    if device.config_dwt_is_available() {
        let _ = device.config_dwt_set_enabled(settings.disable_while_typing);
    }
    let methods = device.config_scroll_methods();
    if !methods.is_empty() {
        let default = device
            .config_scroll_default_method()
            .unwrap_or(ScrollMethod::NoScroll);
        let method = settings
            .scroll_method
            .filter(|method| *method == ScrollMethod::NoScroll || methods.contains(method))
            .unwrap_or(default);
        let _ = device.config_scroll_set_method(method);
    }
    let methods = device.config_click_methods();
    if let Some(method) = settings
        .click_method
        .filter(|method| methods.contains(method))
        .or_else(|| device.config_click_default_method())
    {
        let _ = device.config_click_set_method(method);
    }
}
