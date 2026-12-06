// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::error::Error;

use smithay::{
    desktop::{PopupManager, Space, Window},
    input::{Seat, SeatState},
    reexports::wayland_server::DisplayHandle,
    wayland::{
        compositor::CompositorState,
        foreign_toplevel_list::ForeignToplevelListState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        shell::{wlr_layer::WlrLayerShellState, xdg::XdgShellState},
        shm::ShmState,
    },
};

use crate::handlers::WlrForeignToplevelState;

pub(crate) struct Aurora {
    pub(crate) display: DisplayHandle,
    pub(crate) compositor: CompositorState,
    pub(crate) xdg_shell: XdgShellState,
    pub(crate) layer_shell: WlrLayerShellState,
    pub(crate) foreign_toplevel_list: ForeignToplevelListState,
    pub(crate) wlr_foreign_toplevel: WlrForeignToplevelState,
    pub(crate) data_device: DataDeviceState,
    pub(crate) shm: ShmState,
    pub(crate) seats: SeatState<Self>,
    pub(crate) seat: Seat<Self>,
    pub(crate) space: Space<Window>,
    pub(crate) popups: PopupManager,
}

impl Aurora {
    pub(crate) fn new(display: &DisplayHandle) -> Result<Self, Box<dyn Error>> {
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(display, "fluo");
        seat.add_keyboard(Default::default(), 200, 25)?;
        seat.add_pointer();
        OutputManagerState::new_with_xdg_output::<Self>(display);

        Ok(Self {
            display: display.clone(),
            compositor: CompositorState::new::<Self>(display),
            xdg_shell: XdgShellState::new::<Self>(display),
            layer_shell: WlrLayerShellState::new::<Self>(display),
            foreign_toplevel_list: ForeignToplevelListState::new::<Self>(display),
            wlr_foreign_toplevel: WlrForeignToplevelState::new(display),
            data_device: DataDeviceState::new::<Self>(display),
            shm: ShmState::new::<Self>(display, vec![]),
            seats,
            seat,
            space: Space::default(),
            popups: PopupManager::default(),
        })
    }
}
