// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod compositor;
mod foreign_toplevel_list;
mod layer_shell;
mod wlr_foreign_toplevel;
mod xdg_shell;

pub(crate) use compositor::ClientState;
pub(crate) use wlr_foreign_toplevel::WlrForeignToplevelState;

use smithay::{
    delegate_data_device, delegate_output, delegate_seat, delegate_shm,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    reexports::wayland_server::{
        Resource,
        protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    },
    wayland::{
        buffer::BufferHandler,
        output::OutputHandler,
        selection::{
            SelectionHandler,
            data_device::{
                ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
                set_data_device_focus,
            },
        },
        shm::{ShmHandler, ShmState},
    },
};

use crate::state::Aurora;

impl BufferHandler for Aurora {
    fn buffer_destroyed(&mut self, _buffer: &WlBuffer) {}
}

impl ShmHandler for Aurora {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl SeatHandler for Aurora {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, _image: CursorImageStatus) {}

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|surface| self.display.get_client(surface.id()).ok());
        set_data_device_focus(&self.display, seat, client);
        self.wlr_toplevel_sync_all();
    }
}

impl SelectionHandler for Aurora {
    type SelectionUserData = ();
}

impl DataDeviceHandler for Aurora {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}

impl ClientDndGrabHandler for Aurora {}

impl ServerDndGrabHandler for Aurora {}

impl OutputHandler for Aurora {}

delegate_shm!(Aurora);
delegate_seat!(Aurora);
delegate_output!(Aurora);
delegate_data_device!(Aurora);
