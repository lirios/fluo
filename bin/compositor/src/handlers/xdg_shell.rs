// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    delegate_xdg_shell,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy,
        WindowSurfaceType, find_popup_root_surface, get_popup_toplevel_coords,
        layer_map_for_output,
    },
    input::{
        Seat,
        pointer::{Focus, GrabStartData},
    },
    output::Output,
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
        wayland_server::{
            Resource,
            protocol::{wl_output::WlOutput, wl_seat::WlSeat, wl_surface::WlSurface},
        },
    },
    utils::{Point, SERIAL_COUNTER, Serial},
    wayland::{
        compositor::get_parent,
        shell::xdg::{
            PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
        },
    },
};

use crate::{
    outputs::send_scale,
    state::Aurora,
    window::{Layout, Window, frame::Edges},
};

impl Aurora {
    pub(super) fn commit_toplevel(&mut self, surface: &WlSurface) {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(window) = self.window_for(&root) {
            window.on_commit();
            if &root == surface {
                match window.toplevel() {
                    Some(toplevel) if !toplevel.is_initial_configure_sent() => {
                        send_scale(surface, self.window_scale(&window));
                        toplevel.send_configure();
                    }
                    _ => self.window_commit(&window),
                }
                self.wlr_toplevel_sync(&window);
            }
        }
    }

    pub(super) fn commit_popup(&mut self, surface: &WlSurface) {
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface)
            && !popup.is_initial_configure_sent()
            && let Err(error) = popup.send_configure()
        {
            eprintln!("Could not configure popup: {error}");
        }
    }

    pub(super) fn start_popup_grab(
        &mut self,
        surface: PopupSurface,
        seat: Seat<Self>,
        serial: Serial,
    ) {
        // Nothing in the session may take the input from the lock screen
        if self.is_locked() {
            surface.send_popup_done();
            return;
        }
        let kind = PopupKind::Xdg(surface);
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        if self.window_for(&root).is_none() && !self.is_layer_surface(&root) {
            return;
        }
        let Ok(mut grab) = self.popups.grab_popup(root, kind, &seat, serial) else {
            return;
        };

        let previous = grab.previous_serial().unwrap_or(serial);
        let keyboard = seat.get_keyboard();
        let pointer = seat.get_pointer();
        let taken = keyboard.as_ref().is_some_and(|keyboard| {
            keyboard.is_grabbed() && !(keyboard.has_grab(serial) || keyboard.has_grab(previous))
        }) || pointer.as_ref().is_some_and(|pointer| {
            pointer.is_grabbed() && !(pointer.has_grab(serial) || pointer.has_grab(previous))
        });
        if taken {
            grab.ungrab(PopupUngrabStrategy::All);
            return;
        }

        // Replacing the pointer grab of a parent menu makes Smithay end the
        // keyboard grab with the same serial, which a submenu may share. So
        // drop the parent's keyboard grab first, and set the new one last.
        if let Some(keyboard) = &keyboard {
            keyboard.unset_grab(self);
        }
        if let Some(pointer) = pointer {
            pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
        if let Some(keyboard) = keyboard {
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
    }

    /// Take the keyboard back from a closed popup of a layer surface. Smithay
    /// would return it to the layer surface, which may not even accept it.
    fn release_layer_popup(&mut self, popup: &PopupSurface) {
        let keyboard = self.seat.get_keyboard().unwrap();
        if keyboard.current_focus().as_ref() != Some(popup.wl_surface())
            || !popup
                .get_parent_surface()
                .is_some_and(|parent| self.is_layer_surface(&parent))
        {
            return;
        }
        self.end_popup_grab();
    }

    /// Close the popups holding the keyboard, with their submenus.
    pub(crate) fn dismiss_popups(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        let Some(mut popup) = keyboard
            .current_focus()
            .and_then(|surface| self.popups.find_popup(&surface))
        else {
            return;
        };
        // Dismissing the outermost popup also closes the ones opened from it
        while let PopupKind::Xdg(xdg) = &popup {
            let Some(parent) = xdg
                .get_parent_surface()
                .and_then(|surface| self.popups.find_popup(&surface))
            else {
                break;
            };
            popup = parent;
        }
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        if let Err(error) = PopupManager::dismiss_popup(&root, &popup) {
            eprintln!("Could not dismiss popup: {error}");
        }
        self.end_popup_grab();
    }

    fn end_popup_grab(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.unset_grab(self);
        let pointer = self.seat.get_pointer().unwrap();
        pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), 0);
        self.focus_topmost();
    }

    /// Flip, slide or shrink a popup so that it stays on the output.
    pub(super) fn unconstrain_popup(&mut self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        // The output of the popup's root surface, and where the geometry of that
        // surface is on the desktop
        let place = if let Some(window) = self.window_for(&root) {
            self.space.element_geometry(&window).and_then(|geometry| {
                let insets = window.insets();
                let origin = geometry.loc + Point::from((insets.side, insets.top));
                Some((self.output_for_window(&window)?, origin))
            })
        } else {
            self.space.outputs().find_map(|output| {
                let map = layer_map_for_output(output);
                let layer = map.layer_for_surface(&root, WindowSurfaceType::TOPLEVEL)?;
                let origin = map.layer_geometry(layer)?.loc + self.output_geometry(output)?.loc;
                Some((output.clone(), origin))
            })
        };
        let Some((output, origin)) = place else {
            return;
        };
        let Some(mut target) = self.output_geometry(&output) else {
            return;
        };
        target.loc -= origin + get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// The window to move or resize for a client request, if `serial` is the press
    /// of a button that is still held on that window.
    fn grab_request(
        &self,
        surface: &ToplevelSurface,
        seat: &WlSeat,
        serial: Serial,
    ) -> Option<(Window, GrabStartData<Self>)> {
        let seat = Seat::<Self>::from_resource(seat)?;
        let pointer = seat.get_pointer()?;
        if !pointer.has_grab(serial) {
            return None;
        }
        let start = pointer.grab_start_data()?;
        let (focus, _) = start.focus.as_ref()?;
        if !focus.id().same_client_as(&surface.wl_surface().id()) {
            return None;
        }
        Some((self.window_for(surface.wl_surface())?, start))
    }

    fn toplevel_info_changed(&mut self, surface: &ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            self.foreign_toplevel_update(&window);
            self.wlr_toplevel_sync(&window);
        }
    }

    /// Reply to a state request, which the protocol requires even if nothing changed.
    fn answer_request(&mut self, surface: &ToplevelSurface) {
        if surface.is_initial_configure_sent() {
            surface.send_configure();
        }
    }
}

impl XdgShellHandler for Aurora {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        let window = Window::new(surface);
        // Mapped once it has a buffer; until then it is the least recently used
        self.windows.insert(0, window.clone());
        self.foreign_toplevel_new(&window);
        self.wlr_toplevel_new(&window);
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.toplevel_info_changed(&surface);
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        self.toplevel_info_changed(&surface);
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            self.foreign_toplevel_close(&window);
            self.wlr_toplevel_closed(window.id());
            self.remove_window(&window);
        }
    }

    fn move_request(&mut self, surface: ToplevelSurface, seat: WlSeat, serial: Serial) {
        if let Some((window, start)) = self.grab_request(&surface, &seat, serial) {
            self.start_move(&window, start, serial);
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: WlSeat,
        serial: Serial,
        edges: ResizeEdge,
    ) {
        use ResizeEdge::{Bottom, BottomLeft, BottomRight, Left, Right, Top, TopLeft, TopRight};
        let edges = Edges {
            top: matches!(edges, Top | TopLeft | TopRight),
            bottom: matches!(edges, Bottom | BottomLeft | BottomRight),
            left: matches!(edges, Left | TopLeft | BottomLeft),
            right: matches!(edges, Right | TopRight | BottomRight),
        };
        if let Some((window, start)) = self.grab_request(&surface, &seat, serial) {
            self.start_resize(&window, edges, start, serial);
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            self.set_layout(&window, Layout::Maximized);
        }
        self.answer_request(&surface);
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface())
            && window.state().layout == Layout::Maximized
        {
            self.set_layout(&window, Layout::Floating);
        }
        self.answer_request(&surface);
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, output: Option<WlOutput>) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            let output = output.as_ref().and_then(Output::from_resource);
            self.set_fullscreen(&window, true, output);
        }
        self.answer_request(&surface);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            self.set_fullscreen(&window, false, None);
        }
        self.answer_request(&surface);
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for(surface.wl_surface()) {
            self.minimize_window(&window);
        }
    }

    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        // Popups of layer surfaces get their parent later and are handled there
        self.unconstrain_popup(&surface);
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
        self.unconstrain_popup(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        let Some(seat) = Seat::<Self>::from_resource(&seat) else {
            return;
        };
        // Popups of layer surfaces may ask for the grab before they get their
        // parent, which Qt does: it is started once the parent is known
        if surface.get_parent_surface().is_none() {
            self.pending_popup_grab = Some((surface, seat, serial));
            return;
        }
        self.start_popup_grab(surface, seat, serial);
    }

    fn popup_destroyed(&mut self, surface: PopupSurface) {
        self.release_layer_popup(&surface);
    }
}

delegate_xdg_shell!(Aurora);
