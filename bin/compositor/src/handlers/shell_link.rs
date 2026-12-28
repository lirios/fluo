// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `fluo_shell_v1`, the private link between the compositor and the shell,
//! which only the shell may bind. See docs/architecture/shell-link.md.
//!
//! The compositor asks the shell for the user interface only the shell has,
//! and does not wait for ever for an answer: the caller says what to do
//! instead when there is none.

use fluo_shell_protocol::server::fluo_shell_v1::{self, FluoShellV1, KeyState};
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, backend::ClientId,
};

use super::ClientState;
use crate::state::Aurora;

#[derive(Default)]
pub(crate) struct ShellLink {
    /// What the shell bound, the latest last. One that went away is dropped
    /// when it is looked for.
    links: Vec<FluoShellV1>,
    serial: u32,
    /// The power menu waiting for the shell to say it showed it
    power_menu: Option<u32>,
}

impl ShellLink {
    pub(crate) fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Aurora, FluoShellV1, ()>(1, ());
        Self::default()
    }

    /// The link to ask, if the shell is there
    fn current(&mut self) -> Option<&FluoShellV1> {
        self.links.retain(Resource::is_alive);
        self.links.last()
    }
}

impl Aurora {
    /// Asks the shell to show the power choices. Returns the serial that it
    /// answers with, or nothing when it cannot be asked: there is no shell,
    /// or the session is locked, which the shell does not draw on.
    pub(crate) fn show_power_menu(&mut self) -> Option<u32> {
        if self.is_locked() {
            return None;
        }
        let link = self.shell_link.current()?.clone();
        let serial = self.shell_link.serial.wrapping_add(1);
        self.shell_link.serial = serial;
        self.shell_link.power_menu = Some(serial);
        link.power_menu(serial);
        Some(serial)
    }

    /// Tells the shell that the keys of one of its shortcuts, named after the
    /// settings key, were pressed or released. Returns whether there is a
    /// shell to tell.
    pub(crate) fn send_shortcut(&mut self, name: &str, pressed: bool, time: u32) -> bool {
        let Some(link) = self.shell_link.current() else {
            return false;
        };
        let state = if pressed {
            KeyState::Pressed
        } else {
            KeyState::Released
        };
        link.shortcut(name.to_owned(), state, time);
        true
    }

    /// Tells the shell that a brightness key set the screen to `percent` of
    /// its maximum, for it to show. Not while locked, as nothing of the shell
    /// but the lock screen is visible then.
    pub(crate) fn send_brightness(&mut self, percent: u32) {
        if self.is_locked() {
            return;
        }
        if let Some(link) = self.shell_link.current() {
            link.brightness(percent);
        }
    }

    /// Tells the shell which output the user is at, where it shows what is only
    /// shown once.
    pub(crate) fn send_active_output(&mut self) {
        let Some(output) = self.active_output() else {
            return;
        };
        if let Some(link) = self.shell_link.current() {
            link.active_output(output.name());
        }
    }

    /// Whether the shell has not yet said that it showed the power menu of
    /// this serial
    pub(crate) fn power_menu_pending(&self, serial: u32) -> bool {
        self.shell_link.power_menu == Some(serial)
    }
}

impl GlobalDispatch<FluoShellV1, ()> for Aurora {
    fn bind(
        state: &mut Self,
        _display: &DisplayHandle,
        _client: &Client,
        resource: New<FluoShellV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        state.shell_link.links.push(data_init.init(resource, ()));
        state.send_active_output();
    }

    fn can_view(client: Client, _data: &()) -> bool {
        client
            .get_data::<ClientState>()
            .is_some_and(ClientState::is_shell)
    }
}

impl Dispatch<FluoShellV1, ()> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &FluoShellV1,
        request: fluo_shell_v1::Request,
        _data: &(),
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        if let fluo_shell_v1::Request::PowerMenuShown { serial } = request
            && state.shell_link.power_menu == Some(serial)
        {
            state.shell_link.power_menu = None;
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, resource: &FluoShellV1, _data: &()) {
        state
            .shell_link
            .links
            .retain(|link| link.id() != resource.id());
    }
}
