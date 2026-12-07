// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The protocol side of a [`Window`].
//!
//! Window management only talks to clients through these methods. Each one matches on
//! the kind of surface, so enabling Smithay's `xwayland` feature makes the compiler
//! point at everything an X11 window needs to implement.

use smithay::{
    desktop::WindowSurface,
    reexports::{
        wayland_protocols::xdg::{
            decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode,
            shell::server::xdg_toplevel::State as XdgState,
        },
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Size},
    wayland::{
        compositor::with_states,
        seat::WaylandFocus,
        shell::xdg::{SurfaceCachedState, ToplevelSurface, XdgToplevelSurfaceData},
    },
};

use super::{Layout, Window};

impl Window {
    fn kind(&self) -> &WindowSurface {
        self.0.window.underlying_surface()
    }

    /// The xdg toplevel of a Wayland window, for its protocol handlers.
    pub(crate) fn toplevel(&self) -> Option<&ToplevelSurface> {
        self.0.window.toplevel()
    }

    /// The window's Wayland surface. X11 windows only get one some time after they
    /// are created.
    pub(crate) fn surface(&self) -> Option<WlSurface> {
        self.0
            .window
            .wl_surface()
            .map(|surface| surface.into_owned())
    }

    pub(crate) fn title(&self) -> String {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|data| data.lock().unwrap().title.clone())
                    .unwrap_or_default()
            }),
        }
    }

    pub(crate) fn app_id(&self) -> String {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => with_states(toplevel.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|data| data.lock().unwrap().app_id.clone())
                    .unwrap_or_default()
            }),
        }
    }

    /// Whether this is a dialog or other transient window of `parent`.
    pub(crate) fn is_child_of(&self, parent: &Window) -> bool {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => toplevel
                .parent()
                .is_some_and(|surface| parent.surface() == Some(surface)),
        }
    }

    pub(crate) fn close(&self) {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => toplevel.send_close(),
        }
    }

    fn has_state(&self, flag: XdgState) -> bool {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => {
                toplevel.with_pending_state(|state| state.states.contains(flag))
            }
        }
    }

    fn set_state(&self, flag: XdgState, enabled: bool) {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => toplevel.with_pending_state(|state| {
                if enabled {
                    state.states.set(flag);
                } else {
                    state.states.unset(flag);
                }
            }),
        }
    }

    pub(crate) fn is_fullscreen(&self) -> bool {
        self.has_state(XdgState::Fullscreen)
    }

    pub(crate) fn is_activated(&self) -> bool {
        self.has_state(XdgState::Activated)
    }

    // The setters below take effect at the next call to `configure`

    pub(crate) fn set_fullscreen_state(&self, fullscreen: bool) {
        self.set_state(XdgState::Fullscreen, fullscreen);
    }

    pub(crate) fn set_activated_state(&self, activated: bool) {
        self.set_state(XdgState::Activated, activated);
    }

    pub(crate) fn set_layout_state(&self, layout: Layout) {
        self.set_state(XdgState::Maximized, layout == Layout::Maximized);
        self.set_state(XdgState::TiledLeft, layout == Layout::TiledLeft);
        self.set_state(XdgState::TiledRight, layout == Layout::TiledRight);
    }

    pub(crate) fn set_resizing_state(&self, resizing: bool) {
        self.set_state(XdgState::Resizing, resizing);
    }

    /// Ask for a client size, or let the client choose with `None`.
    pub(crate) fn set_size(&self, size: Option<Size<i32, Logical>>) {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => {
                toplevel.with_pending_state(|state| state.size = size);
            }
        }
    }

    /// Send pending changes to the client.
    pub(crate) fn configure(&self) {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => {
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_pending_configure();
                }
            }
        }
    }

    /// Tell the client where its content is on screen.
    pub(crate) fn set_position(&self, _content_origin: Point<i32, Logical>) {
        match self.kind() {
            // Wayland clients do not know their position
            WindowSurface::Wayland(_) => {}
        }
    }

    /// Whether the client has caught up with the end of an interactive resize.
    pub(crate) fn is_resize_committed(&self) -> bool {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => {
                !toplevel.current_state().states.contains(XdgState::Resizing)
            }
        }
    }

    /// Whether Fluo draws the decorations, going by what the client has committed.
    pub(crate) fn is_decorated(&self) -> bool {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => {
                let state = toplevel.current_state();
                state.decoration_mode == Some(DecorationMode::ServerSide)
                    && !state.states.contains(XdgState::Fullscreen)
            }
        }
    }

    /// Like [`Self::is_decorated`], for the state about to be sent to the client.
    pub(crate) fn will_be_decorated(&self) -> bool {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => toplevel.with_pending_state(|state| {
                state.decoration_mode == Some(DecorationMode::ServerSide)
                    && !state.states.contains(XdgState::Fullscreen)
            }),
        }
    }

    /// Minimum and maximum client sizes, where zero means no limit.
    pub(crate) fn size_limits(&self) -> (Size<i32, Logical>, Size<i32, Logical>) {
        match self.kind() {
            WindowSurface::Wayland(toplevel) => with_states(toplevel.wl_surface(), |states| {
                let mut cached = states.cached_state.get::<SurfaceCachedState>();
                let current = cached.current();
                (current.min_size, current.max_size)
            }),
        }
    }
}
