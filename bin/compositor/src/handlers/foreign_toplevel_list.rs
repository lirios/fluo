// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    delegate_foreign_toplevel_list,
    wayland::foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState},
};

use crate::{state::Aurora, window::Window};

impl ForeignToplevelListHandler for Aurora {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevel_list
    }
}

impl Aurora {
    /// Announce a new window to `ext-foreign-toplevel-list` clients.
    pub(super) fn foreign_toplevel_new(&mut self, window: &Window) {
        let handle = self
            .foreign_toplevel_list
            .new_toplevel::<Self>(window.title(), window.app_id());
        window.update_state(|state| state.listing = Some(handle));
    }

    /// Propagate title and app id changes of a window.
    pub(super) fn foreign_toplevel_update(&mut self, window: &Window) {
        if let Some(handle) = &window.state().listing {
            handle.send_title(&window.title());
            handle.send_app_id(&window.app_id());
            handle.send_done();
        }
    }

    /// Tell clients the window is gone.
    pub(super) fn foreign_toplevel_close(&mut self, window: &Window) {
        if let Some(handle) = window.update_state(|state| state.listing.take()) {
            handle.send_closed();
        }
    }
}

delegate_foreign_toplevel_list!(Aurora);
