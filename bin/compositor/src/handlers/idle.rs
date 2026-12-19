// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `idle-inhibit-unstable-v1`, with which video players keep the screen on,
//! and `ext-idle-notify-v1`, which tells clients that the user is away.
//!
//! smithay's idle notifier needs the event loop to run over the compositor's
//! state, so Fluo serves that protocol itself, on [`crate::idle`].

use std::time::{Duration, Instant};

use smithay::{
    delegate_idle_inhibit,
    reexports::{
        wayland_protocols::ext::idle_notify::v1::server::{
            ext_idle_notification_v1::{self, ExtIdleNotificationV1},
            ext_idle_notifier_v1::{self, ExtIdleNotifierV1},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, backend::ClientId,
            protocol::wl_surface::WlSurface,
        },
    },
    wayland::idle_inhibit::IdleInhibitHandler,
};

use crate::{idle::Watched, state::Aurora};

/// The version with `get_input_idle_notification`
const NOTIFIER_VERSION: u32 = 2;

pub(crate) fn create_idle_notifier(display: &DisplayHandle) {
    display.create_global::<Aurora, ExtIdleNotifierV1, ()>(NOTIFIER_VERSION, ());
}

impl IdleInhibitHandler for Aurora {
    fn inhibit(&mut self, surface: WlSurface) {
        self.idle.inhibitors.push(surface);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        // A surface may have more than one
        let inhibitors = &mut self.idle.inhibitors;
        if let Some(index) = inhibitors.iter().position(|other| *other == surface) {
            inhibitors.swap_remove(index);
        }
    }
}

delegate_idle_inhibit!(Aurora);

impl GlobalDispatch<ExtIdleNotifierV1, ()> for Aurora {
    fn bind(
        _state: &mut Self,
        _display: &DisplayHandle,
        _client: &Client,
        resource: New<ExtIdleNotifierV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &ExtIdleNotifierV1,
        request: ext_idle_notifier_v1::Request,
        _data: &(),
        _display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        // There is a single seat
        let (id, timeout, ignores_inhibitors) = match request {
            ext_idle_notifier_v1::Request::GetIdleNotification { id, timeout, .. } => {
                (id, timeout, false)
            }
            ext_idle_notifier_v1::Request::GetInputIdleNotification { id, timeout, .. } => {
                (id, timeout, true)
            }
            _ => return,
        };
        let notification = data_init.init(id, ());
        state.idle.tracker.add(
            Watched::Client(notification),
            Duration::from_millis(timeout.into()),
            ignores_inhibitors,
            Instant::now(),
        );
    }
}

impl Dispatch<ExtIdleNotificationV1, ()> for Aurora {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ExtIdleNotificationV1,
        _request: ext_idle_notification_v1::Request,
        _data: &(),
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        // Only destroy, which `destroyed` follows
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ExtIdleNotificationV1,
        _data: &(),
    ) {
        let gone = Watched::Client(resource.clone());
        state.idle.tracker.remove(|watched| *watched == gone);
    }
}
