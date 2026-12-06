// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    delegate_xdg_shell,
    desktop::{PopupKind, Window},
    reexports::wayland_server::protocol::{wl_seat::WlSeat, wl_surface::WlSurface},
    utils::Serial,
    wayland::{
        compositor::{get_parent, with_states},
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
            XdgToplevelSurfaceData,
        },
    },
};

use crate::state::Aurora;

impl Aurora {
    pub(super) fn commit_toplevel(&mut self, surface: &WlSurface) {
        self.wlr_toplevel_sync(surface);
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(window) = self.space.elements().find(|window| {
            window
                .toplevel()
                .is_some_and(|toplevel| toplevel.wl_surface() == &root)
        }) {
            window.on_commit();
            if &root == surface {
                let configured = with_states(surface, |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .unwrap()
                        .lock()
                        .unwrap()
                        .initial_configure_sent
                });
                if !configured {
                    window.toplevel().unwrap().send_configure();
                }
            }
        }
    }

    pub(super) fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                if let Err(error) = popup.send_configure() {
                    eprintln!("Could not configure popup: {error}");
                }
            }
        }
    }
}

impl XdgShellHandler for Aurora {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        self.foreign_toplevel_new(&surface);
        self.wlr_toplevel_new(surface.wl_surface());
        let offset = 24 + (self.space.elements().count() % 8) as i32 * 28;
        self.space
            .map_element(Window::new_wayland_window(surface), (offset, offset), true);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.foreign_toplevel_update(&surface);
        self.wlr_toplevel_sync(surface.wl_surface());
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.foreign_toplevel_update(&surface);
        self.wlr_toplevel_sync(surface.wl_surface());
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.foreign_toplevel_close(&surface);
        self.wlr_toplevel_closed(surface.wl_surface());
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            eprintln!("Could not track popup: {error}");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        surface.send_repositioned(token);
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}
}

delegate_xdg_shell!(Aurora);
