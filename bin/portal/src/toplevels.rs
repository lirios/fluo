// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which applications have windows, and which one is in the foreground, from
//! the compositor's `wlr-foreign-toplevel-management` interface.
//!
//! Neither smithay-client-toolkit nor cosmic-client-toolkit helps here: the
//! first only wraps `ext-foreign-toplevel-list`, which has no activated
//! state, and the second needs COSMIC's own protocols for it. So this is a
//! plain wayland-client on a thread of its own.

use std::{collections::HashMap, thread};

use tokio::sync::watch;
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::ObjectId,
    event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::WlRegistry,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

/// Application ID to state: [`RUNNING`] or [`ACTIVE`]
pub(crate) type AppStates = HashMap<String, u32>;

/// At least one window is open
pub(crate) const RUNNING: u32 = 1;
/// A window is in the foreground
pub(crate) const ACTIVE: u32 = 2;

// zwlr_foreign_toplevel_handle_v1.state
const STATE_ACTIVATED: u32 = 2;

/// Follows the toplevels; without a compositor the states stay empty
pub(crate) fn watch() -> watch::Receiver<AppStates> {
    let (sender, receiver) = watch::channel(AppStates::new());
    match Connection::connect_to_env() {
        Ok(connection) => {
            let spawned = thread::Builder::new()
                .name("toplevels".into())
                .spawn(move || {
                    if let Err(error) = run(connection, sender) {
                        eprintln!("Stopped following windows: {error}");
                    }
                });
            if let Err(error) = spawned {
                eprintln!("Cannot follow windows: {error}");
            }
        }
        Err(error) => eprintln!("Cannot follow windows without Wayland: {error}"),
    }
    receiver
}

/// The state of each application with a window
pub(crate) fn app_states<'a>(windows: impl IntoIterator<Item = (&'a str, bool)>) -> AppStates {
    let mut states = AppStates::new();
    for (app_id, activated) in windows {
        if app_id.is_empty() {
            continue;
        }
        let state = if activated { ACTIVE } else { RUNNING };
        let current = states.entry(app_id.to_owned()).or_insert(state);
        *current = (*current).max(state);
    }
    states
}

#[derive(Default)]
struct Toplevel {
    app_id: String,
    activated: bool,
    pending_app_id: Option<String>,
    pending_activated: Option<bool>,
}

struct State {
    toplevels: HashMap<ObjectId, Toplevel>,
    sender: watch::Sender<AppStates>,
    finished: bool,
}

impl State {
    fn publish(&self) {
        let states = app_states(
            self.toplevels
                .values()
                .map(|toplevel| (toplevel.app_id.as_str(), toplevel.activated)),
        );
        self.sender.send_if_modified(|current| {
            let changed = *current != states;
            *current = states;
            changed
        });
    }
}

fn run(connection: Connection, sender: watch::Sender<AppStates>) -> Result<(), String> {
    let (globals, mut queue) =
        registry_queue_init::<State>(&connection).map_err(|error| error.to_string())?;
    let handle = queue.handle();
    let _manager: ZwlrForeignToplevelManagerV1 = globals
        .bind(&handle, 1..=3, ())
        .map_err(|error| format!("the compositor has no window list: {error}"))?;
    let mut state = State {
        toplevels: HashMap::new(),
        sender,
        finished: false,
    };
    while !state.finished {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } => {
                state.toplevels.insert(toplevel.id(), Toplevel::default());
            }
            zwlr_foreign_toplevel_manager_v1::Event::Finished => {
                state.finished = true;
                state.toplevels.clear();
                state.publish();
            }
            _ => {}
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let id = handle.id();
        match event {
            zwlr_foreign_toplevel_handle_v1::Event::AppId { app_id } => {
                if let Some(toplevel) = state.toplevels.get_mut(&id) {
                    toplevel.pending_app_id = Some(app_id);
                }
            }
            zwlr_foreign_toplevel_handle_v1::Event::State { state: states } => {
                let activated = states
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|bytes| u32::from_ne_bytes(*bytes) == STATE_ACTIVATED);
                if let Some(toplevel) = state.toplevels.get_mut(&id) {
                    toplevel.pending_activated = Some(activated);
                }
            }
            zwlr_foreign_toplevel_handle_v1::Event::Done => {
                if let Some(toplevel) = state.toplevels.get_mut(&id) {
                    if let Some(app_id) = toplevel.pending_app_id.take() {
                        toplevel.app_id = app_id;
                    }
                    if let Some(activated) = toplevel.pending_activated.take() {
                        toplevel.activated = activated;
                    }
                }
                state.publish();
            }
            zwlr_foreign_toplevel_handle_v1::Event::Closed => {
                state.toplevels.remove(&id);
                handle.destroy();
                state.publish();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_active_window_makes_its_application_active() {
        let states = app_states([
            ("org.example.Editor", false),
            ("org.example.Editor", true),
            ("org.example.Editor", false),
            ("org.example.Viewer", false),
            ("", true),
        ]);
        assert_eq!(states.len(), 2);
        assert_eq!(states["org.example.Editor"], ACTIVE);
        assert_eq!(states["org.example.Viewer"], RUNNING);
    }
}
