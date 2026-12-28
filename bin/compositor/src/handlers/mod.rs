// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

mod compositor;
mod decoration;
pub(crate) mod dmabuf;
mod foreign_toplevel_list;
mod idle;
mod layer_shell;
mod output_management;
mod session_lock;
mod shell_link;
mod shortcuts_inhibit;
mod wlr_foreign_toplevel;
mod xdg_shell;

pub(crate) use compositor::ClientState;
pub(crate) use idle::create_idle_notifier;
pub(crate) use output_management::{OutputManagement, ScreenBackend};
pub(crate) use session_lock::{SessionLock, lock_manager};
pub(crate) use shell_link::ShellLink;
pub(crate) use wlr_foreign_toplevel::WlrForeignToplevelState;

use smithay::{
    delegate_cursor_shape, delegate_data_device, delegate_output, delegate_seat, delegate_shm,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    output::Output,
    reexports::wayland_server::{
        Resource,
        protocol::{
            wl_buffer::WlBuffer, wl_data_source::WlDataSource, wl_output::WlOutput,
            wl_surface::WlSurface,
        },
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
        tablet_manager::TabletSeatHandler,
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

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focused: Option<&WlSurface>) {
        let client = focused.and_then(|surface| self.display.get_client(surface.id()).ok());
        set_data_device_focus(&self.display, seat, client);
        self.update_activation(focused);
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

impl ClientDndGrabHandler for Aurora {
    fn started(
        &mut self,
        _source: Option<WlDataSource>,
        icon: Option<WlSurface>,
        _seat: Seat<Self>,
    ) {
        self.dnd_icon = icon;
    }

    fn dropped(&mut self, _target: Option<WlSurface>, _validated: bool, _seat: Seat<Self>) {
        self.dnd_icon = None;
    }
}

impl ServerDndGrabHandler for Aurora {}

impl OutputHandler for Aurora {
    fn output_bound(&mut self, output: Output, wl_output: WlOutput) {
        self.wlr_toplevel_output_bound(&output, &wl_output);
    }
}

// Required by cursor-shape, which also serves tablet tools
impl TabletSeatHandler for Aurora {}

delegate_shm!(Aurora);
delegate_seat!(Aurora);
delegate_output!(Aurora);
delegate_data_device!(Aurora);
delegate_cursor_shape!(Aurora);
