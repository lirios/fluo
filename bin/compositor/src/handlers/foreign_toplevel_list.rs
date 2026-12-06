// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    delegate_foreign_toplevel_list,
    wayland::{
        compositor::with_states,
        foreign_toplevel_list::{
            ForeignToplevelHandle, ForeignToplevelListHandler, ForeignToplevelListState,
        },
        shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use crate::state::Aurora;

impl ForeignToplevelListHandler for Aurora {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevel_list
    }
}

impl Aurora {
    /// Announce a new toplevel to `ext-foreign-toplevel-list` clients and
    /// attach the handle to the surface so it can be found later.
    pub(super) fn foreign_toplevel_new(&mut self, surface: &ToplevelSurface) {
        let (title, app_id) = toplevel_info(surface);
        let handle = self
            .foreign_toplevel_list
            .new_toplevel::<Self>(title, app_id);
        with_states(surface.wl_surface(), |states| {
            states.data_map.insert_if_missing_threadsafe(|| handle);
        });
    }

    /// Propagate title and app id changes of a toplevel.
    pub(super) fn foreign_toplevel_update(&mut self, surface: &ToplevelSurface) {
        let Some(handle) = foreign_handle(surface) else {
            return;
        };
        let (title, app_id) = toplevel_info(surface);
        handle.send_title(&title);
        handle.send_app_id(&app_id);
        handle.send_done();
    }

    /// Tell clients the toplevel is gone.
    pub(super) fn foreign_toplevel_close(&mut self, surface: &ToplevelSurface) {
        if let Some(handle) = foreign_handle(surface) {
            handle.send_closed();
        }
    }
}

fn foreign_handle(surface: &ToplevelSurface) -> Option<ForeignToplevelHandle> {
    with_states(surface.wl_surface(), |states| {
        states.data_map.get::<ForeignToplevelHandle>().cloned()
    })
}

fn toplevel_info(surface: &ToplevelSurface) -> (String, String) {
    with_states(surface.wl_surface(), |states| {
        let attributes = states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .unwrap()
            .lock()
            .unwrap();
        (
            attributes.title.clone().unwrap_or_default(),
            attributes.app_id.clone().unwrap_or_default(),
        )
    })
}

delegate_foreign_toplevel_list!(Aurora);
