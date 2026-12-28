// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Server side of `wlr-foreign-toplevel-management-unstable-v1`, which task bars
//! (such as Quickshell's `ToplevelManager`) use to list and control windows.

use smithay::{
    output::Output,
    reexports::{
        wayland_protocols_wlr::foreign_toplevel::v1::server::{
            zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
            zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
            backend::ClientId, protocol::wl_output::WlOutput,
        },
    },
    utils::Rectangle,
};

use crate::{
    state::Aurora,
    window::{Icon, Layout, Window, WindowId},
};

const VERSION: u32 = 3;

// Values of zwlr_foreign_toplevel_handle_v1.state
const STATE_MAXIMIZED: u32 = 0;
const STATE_MINIMIZED: u32 = 1;
const STATE_ACTIVATED: u32 = 2;
const STATE_FULLSCREEN: u32 = 3;

struct Entry {
    window: WindowId,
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
        let Ok(handle) = client.create_resource::<ZwlrForeignToplevelHandleV1, WindowId, Aurora>(
            display,
            manager.version(),
            entry.window,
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
    fn wlr_toplevel_snapshot(&self, window: &Window) -> (String, String, Vec<u32>, Vec<Output>) {
        let mut states = Vec::new();
        if window.state().layout == Layout::Maximized {
            states.push(STATE_MAXIMIZED);
        }
        if window.state().minimized {
            states.push(STATE_MINIMIZED);
        }
        if window.is_activated() {
            states.push(STATE_ACTIVATED);
        }
        if window.is_fullscreen() {
            states.push(STATE_FULLSCREEN);
        }
        let outputs = self.space.outputs_for_element(window);
        (window.title(), window.app_id(), states, outputs)
    }

    /// Announce a new window to every bound task bar.
    pub(super) fn wlr_toplevel_new(&mut self, window: &Window) {
        let (title, app_id, states, outputs) = self.wlr_toplevel_snapshot(window);
        let mut entry = Entry {
            window: window.id(),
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

    /// Send whatever changed (title, app id, state) for `window`.
    pub(crate) fn wlr_toplevel_sync(&mut self, window: &Window) {
        let (title, app_id, states, outputs) = self.wlr_toplevel_snapshot(window);
        let Some(entry) = self
            .wlr_foreign_toplevel
            .entries
            .iter_mut()
            .find(|entry| entry.window == window.id())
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

    /// Tells task bars which windows moved to other outputs, or resized onto
    /// them.
    pub(crate) fn wlr_toplevel_sync_outputs(&mut self) {
        let moved: Vec<_> = self
            .windows
            .iter()
            .filter(|window| {
                let id = window.id();
                let entries = &self.wlr_foreign_toplevel.entries;
                let entry = entries.iter().find(|entry| entry.window == id);
                entry.is_some_and(|entry| entry.outputs != self.space.outputs_for_element(window))
            })
            .cloned()
            .collect();
        for window in moved {
            self.wlr_toplevel_sync(&window);
        }
    }

    /// Tells a client that learned about an output late which windows are on it.
    pub(super) fn wlr_toplevel_output_bound(&self, output: &Output, wl_output: &WlOutput) {
        for entry in &self.wlr_foreign_toplevel.entries {
            if !entry.outputs.contains(output) {
                continue;
            }
            for handle in &entry.handles {
                if handle.id().same_client_as(&wl_output.id()) {
                    handle.output_enter(wl_output);
                    handle.done();
                }
            }
        }
    }

    /// Sync every window, used when the keyboard focus moves.
    pub(crate) fn wlr_toplevel_sync_all(&mut self) {
        for window in self.windows.clone() {
            self.wlr_toplevel_sync(&window);
        }
    }

    pub(super) fn wlr_toplevel_closed(&mut self, window: WindowId) {
        let entries = &mut self.wlr_foreign_toplevel.entries;
        if let Some(index) = entries.iter().position(|entry| entry.window == window) {
            let entry = entries.remove(index);
            entry.handles.iter().for_each(|h| h.closed());
        }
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

impl Dispatch<ZwlrForeignToplevelHandleV1, WindowId> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrForeignToplevelHandleV1,
        request: zwlr_foreign_toplevel_handle_v1::Request,
        window: &WindowId,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::Request;
        let Some(window) = state.window_by_id(*window) else {
            return;
        };
        match request {
            Request::Activate { .. } => {
                state.activate_window(&window);
                state.set_active_output_of(&window);
            }
            Request::Close => state.close_window(&window),
            Request::SetMaximized => state.set_layout(&window, Layout::Maximized),
            Request::UnsetMaximized => {
                if window.state().layout == Layout::Maximized {
                    state.set_layout(&window, Layout::Floating);
                }
            }
            Request::SetMinimized => state.minimize_window(&window),
            Request::UnsetMinimized => {
                if window.state().minimized {
                    state.activate_window(&window);
                    state.set_active_output_of(&window);
                }
            }
            Request::SetRectangle {
                surface,
                x,
                y,
                width,
                height,
            } => {
                if width < 0 || height < 0 {
                    resource.post_error(
                        zwlr_foreign_toplevel_handle_v1::Error::InvalidRectangle,
                        "negative rectangle size",
                    );
                    return;
                }
                window.update_state(|state| {
                    state
                        .icons
                        .retain(|icon| icon.surface.is_alive() && icon.surface != surface);
                    // An empty rectangle only removes the previous one
                    if width > 0 && height > 0 {
                        state.icons.push(Icon {
                            surface,
                            rect: Rectangle::new((x, y).into(), (width, height).into()),
                        });
                    }
                });
            }
            Request::SetFullscreen { output } => {
                let output = output.as_ref().and_then(Output::from_resource);
                state.set_fullscreen(&window, true, output);
            }
            Request::UnsetFullscreen => state.set_fullscreen(&window, false, None),
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        resource: &ZwlrForeignToplevelHandleV1,
        window: &WindowId,
    ) {
        if let Some(entry) = state
            .wlr_foreign_toplevel
            .entries
            .iter_mut()
            .find(|entry| entry.window == *window)
        {
            entry.handles.retain(|handle| handle != resource);
        }
    }
}
