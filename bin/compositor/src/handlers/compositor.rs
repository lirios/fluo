// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_compositor,
    reexports::wayland_server::{
        Client,
        backend::{ClientData, ClientId, DisconnectReason},
        protocol::wl_surface::WlSurface,
    },
    wayland::compositor::{
        CompositorClientState, CompositorHandler, CompositorState, add_pre_commit_hook,
        is_sync_subsurface,
    },
};

use crate::state::Aurora;

#[derive(Default)]
pub(crate) struct ClientState {
    compositor: CompositorClientState,
    shell: bool,
}

impl ClientState {
    /// The state of the shell's private connection, which may do more than others.
    pub(crate) fn shell() -> Self {
        Self {
            shell: true,
            ..Default::default()
        }
    }

    pub(crate) fn is_shell(&self) -> bool {
        self.shell
    }
}

impl ClientData for ClientState {
    fn initialized(&self, _id: ClientId) {}

    fn disconnected(&self, _id: ClientId, _reason: DisconnectReason) {}
}

impl CompositorHandler for Aurora {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client.get_data::<ClientState>().unwrap().compositor
    }

    fn new_surface(&mut self, surface: &WlSurface) {
        // Added before any role, so that it runs before the hooks of the roles
        add_pre_commit_hook::<Self, _>(surface, |state, _, surface| {
            state.pre_commit_layer_surface(surface);
            state.pre_commit_lock_surface(surface);
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        if is_sync_subsurface(surface) {
            return;
        }

        self.commit_toplevel(surface);
        // Popups are tracked first so that their window is found
        self.commit_popup(surface);
        self.commit_layer_surface(surface);
    }
}

delegate_compositor!(Aurora);
