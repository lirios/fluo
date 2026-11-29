// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod compositor;
mod layer_shell;
mod xdg_shell;

pub(crate) use compositor::ClientState;

use smithay::{
    delegate_output, delegate_seat, delegate_shm,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    reexports::wayland_server::protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    wayland::{
        buffer::BufferHandler,
        output::OutputHandler,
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
}

impl OutputHandler for Aurora {}

delegate_shm!(Aurora);
delegate_seat!(Aurora);
delegate_output!(Aurora);
