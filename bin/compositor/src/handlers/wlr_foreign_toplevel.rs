// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Server side of `wlr-foreign-toplevel-management-unstable-v1`, which task bars
//! (such as Quickshell's `ToplevelManager`) use to list and control windows.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::State as XdgState,
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
            zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::ClientId, protocol::wl_surface::WlSurface,
        },
    },
    utils::SERIAL_COUNTER,
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

use crate::state::Aurora;

const VERSION: u32 = 3;

// Values of zwlr_foreign_toplevel_handle_v1.state
const STATE_MAXIMIZED: u32 = 0;
const STATE_ACTIVATED: u32 = 2;
const STATE_FULLSCREEN: u32 = 3;

struct Entry {
    surface: WlSurface,
    handles: Vec<ZwlrForeignToplevelHandleV1>,
    title: String,
    app_id: String,
    states: Vec<u32>,
    outputs: Vec<Output>,
}

pub(crate) struct WlrForeignToplevelState {
    display: DisplayHandle,
    managers: Vec<ZwlrForeignToplevelManagerV1>,
    entries: Vec<Entry>,
}

impl WlrForeignToplevelState {
    pub(crate) fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Aurora, ZwlrForeignToplevelManagerV1, ()>(VERSION, ());
        Self {
            display: display.clone(),
            managers: Vec::new(),
            entries: Vec::new(),
        }
    }

    /// Create a handle for `entry` in the client owning `manager` and send its state.
    fn announce(
        display: &DisplayHandle,
        client: &Client,
        manager: &ZwlrForeignToplevelManagerV1,
        entry: &mut Entry,
    ) {
        let Ok(handle) = client.create_resource::<ZwlrForeignToplevelHandleV1, WlSurface, Aurora>(
            display,
            manager.version(),
            entry.surface.clone(),
        ) else {
            return;
        };
        manager.toplevel(&handle);
        handle.title(entry.title.clone());
        handle.app_id(entry.app_id.clone());
        handle.state(encode(&entry.states));
        for output in &entry.outputs {
            send_output(&handle, output, true);
        }
        handle.done();
        entry.handles.push(handle);
    }
}

fn send_output(handle: &ZwlrForeignToplevelHandleV1, output: &Output, enter: bool) {
    let Ok(client) = handle.client().ok_or(()) else {
        return;
    };
    for wl_output in output.client_outputs(&client) {
        if enter {
            handle.output_enter(&wl_output);
        } else {
            handle.output_leave(&wl_output);
        }
    }
}

fn encode(states: &[u32]) -> Vec<u8> {
    states
        .iter()
        .flat_map(|state| state.to_ne_bytes())
        .collect()
}

impl Aurora {
    fn window_for(&self, surface: &WlSurface) -> Option<Window> {
        self.space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == surface)
            })
            .cloned()
    }

    fn wlr_toplevel_snapshot(
        &self,
        surface: &WlSurface,
    ) -> (String, String, Vec<u32>, Vec<Output>) {
        let (title, app_id) = with_states(surface, |states| {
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
        });
        let mut states = Vec::new();
        if let Some(toplevel) = self.window_for(surface).and_then(|w| w.toplevel().cloned()) {
            let (maximized, fullscreen) = toplevel.with_pending_state(|state| {
                (
                    state.states.contains(XdgState::Maximized),
                    state.states.contains(XdgState::Fullscreen),
                )
            });
            if maximized {
                states.push(STATE_MAXIMIZED);
            }
            if fullscreen {
                states.push(STATE_FULLSCREEN);
            }
        }
        let focused = self
            .seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.current_focus());
        if focused.as_ref() == Some(surface) {
            states.push(STATE_ACTIVATED);
        }
        let outputs = self
            .window_for(surface)
            .map(|window| self.space.outputs_for_element(&window))
            .unwrap_or_default();
        (title, app_id, states, outputs)
    }

    /// Announce a new toplevel to every bound task bar.
    pub(super) fn wlr_toplevel_new(&mut self, surface: &WlSurface) {
        let (title, app_id, states, outputs) = self.wlr_toplevel_snapshot(surface);
        let mut entry = Entry {
            surface: surface.clone(),
            handles: Vec::new(),
            title,
            app_id,
            states,
            outputs,
        };
        let state = &mut self.wlr_foreign_toplevel;
        for manager in &state.managers {
            if let Ok(client) = state.display.get_client(manager.id()) {
                WlrForeignToplevelState::announce(&state.display, &client, manager, &mut entry);
            }
        }
        state.entries.push(entry);
    }

    /// Send whatever changed (title, app id, state) for `surface`.
    pub(super) fn wlr_toplevel_sync(&mut self, surface: &WlSurface) {
        // Commits also arrive for popups and subsurfaces, which have no toplevel data
        if !self
            .wlr_foreign_toplevel
            .entries
            .iter()
            .any(|entry| &entry.surface == surface)
        {
            return;
        }
        let (title, app_id, states, outputs) = self.wlr_toplevel_snapshot(surface);
        let Some(entry) = self
            .wlr_foreign_toplevel
            .entries
            .iter_mut()
            .find(|entry| &entry.surface == surface)
        else {
            return;
        };
        let mut changed = false;
        if entry.title != title {
            entry.title = title;
            entry
                .handles
                .iter()
                .for_each(|h| h.title(entry.title.clone()));
            changed = true;
        }
        if entry.app_id != app_id {
            entry.app_id = app_id;
            entry
                .handles
                .iter()
                .for_each(|h| h.app_id(entry.app_id.clone()));
            changed = true;
        }
        if entry.states != states {
            entry.states = states;
            entry
                .handles
                .iter()
                .for_each(|h| h.state(encode(&entry.states)));
            changed = true;
        }
        if entry.outputs != outputs {
            for handle in &entry.handles {
                for output in entry.outputs.iter().filter(|o| !outputs.contains(o)) {
                    send_output(handle, output, false);
                }
                for output in outputs.iter().filter(|o| !entry.outputs.contains(o)) {
                    send_output(handle, output, true);
                }
            }
            entry.outputs = outputs;
            changed = true;
        }
        if changed {
            entry.handles.iter().for_each(|h| h.done());
        }
    }

    /// Sync every toplevel, used when the keyboard focus moves.
    pub(super) fn wlr_toplevel_sync_all(&mut self) {
        let surfaces: Vec<_> = self
            .wlr_foreign_toplevel
            .entries
            .iter()
            .map(|entry| entry.surface.clone())
            .collect();
        for surface in surfaces {
            self.wlr_toplevel_sync(&surface);
        }
    }

    pub(super) fn wlr_toplevel_closed(&mut self, surface: &WlSurface) {
        let entries = &mut self.wlr_foreign_toplevel.entries;
        if let Some(index) = entries.iter().position(|entry| &entry.surface == surface) {
            let entry = entries.remove(index);
            entry.handles.iter().for_each(|h| h.closed());
        }
    }

    fn wlr_toplevel_activate(&mut self, surface: &WlSurface) {
        let Some(window) = self.window_for(surface) else {
            return;
        };
        self.space.raise_element(&window, true);
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, Some(surface.clone()), SERIAL_COUNTER.next_serial());
    }

    fn wlr_toplevel_set_state(&mut self, surface: &WlSurface, state: XdgState, enable: bool) {
        let Some(toplevel) = self.window_for(surface).and_then(|w| w.toplevel().cloned()) else {
            return;
        };
        let size = self
            .space
            .outputs()
            .next()
            .and_then(|output| self.space.output_geometry(output))
            .map(|geometry| geometry.size);
        toplevel.with_pending_state(|pending| {
            if enable {
                pending.states.set(state);
                pending.size = size;
            } else {
                pending.states.unset(state);
                pending.size = None;
            }
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_pending_configure();
        }
        self.wlr_toplevel_sync(surface);
    }
}

impl GlobalDispatch<ZwlrForeignToplevelManagerV1, ()> for Aurora {
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        client: &Client,
        resource: New<ZwlrForeignToplevelManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager = data_init.init(resource, ());
        let toplevels = &mut state.wlr_foreign_toplevel;
        for entry in &mut toplevels.entries {
            WlrForeignToplevelState::announce(display, client, &manager, entry);
        }
        toplevels.managers.push(manager);
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrForeignToplevelManagerV1,
        request: zwlr_foreign_toplevel_manager_v1::Request,
        _data: &(),
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Request::Stop = request {
            state
                .wlr_foreign_toplevel
                .managers
                .retain(|m| m != resource);
            resource.finished();
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ZwlrForeignToplevelManagerV1,
        _data: &(),
    ) {
        state
            .wlr_foreign_toplevel
            .managers
            .retain(|m| m != resource);
    }
}

impl Dispatch<ZwlrForeignToplevelHandleV1, WlSurface> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &ZwlrForeignToplevelHandleV1,
        request: zwlr_foreign_toplevel_handle_v1::Request,
        surface: &WlSurface,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::Request;
        match request {
            Request::Activate { .. } => state.wlr_toplevel_activate(surface),
            Request::Close => {
                if let Some(toplevel) = state
                    .window_for(surface)
                    .and_then(|w| w.toplevel().cloned())
                {
                    toplevel.send_close();
                }
            }
            Request::SetMaximized => {
                state.wlr_toplevel_set_state(surface, XdgState::Maximized, true)
            }
            Request::UnsetMaximized => {
                state.wlr_toplevel_set_state(surface, XdgState::Maximized, false)
            }
            Request::SetFullscreen { .. } => {
                state.wlr_toplevel_set_state(surface, XdgState::Fullscreen, true)
            }
            Request::UnsetFullscreen => {
                state.wlr_toplevel_set_state(surface, XdgState::Fullscreen, false)
            }
            // Minimizing is not supported by the compositor yet
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ZwlrForeignToplevelHandleV1,
        surface: &WlSurface,
    ) {
        if let Some(entry) = state
            .wlr_foreign_toplevel
            .entries
            .iter_mut()
            .find(|entry| &entry.surface == surface)
        {
            entry.handles.retain(|handle| handle != resource);
        }
    }
}
