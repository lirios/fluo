// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! ext-session-lock. While locked, only the lock surfaces, one for each
//! output, are drawn and take input.
//!
//! The session stays locked until the lock client asks to unlock: if it goes away
//! the screen stays blank, and a new lock client can take over.
//!
//! TODO: The protocol only stops input to normal clients, so the lock may still
//! let some through. Handle global actions that are safe while locked, such as
//! volume, brightness and media keys. Let privileged surfaces take input too,
//! like an on-screen keyboard to type the password on a touch screen.

use smithay::{
    delegate_session_lock,
    desktop::{WindowSurfaceType, utils::under_from_surface_tree},
    input::pointer::{CursorImageStatus, Focus, GrabStartData},
    output::Output,
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{
            Client, DisplayHandle, Resource,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::{BufferAssignment, SurfaceAttributes, get_parent, get_role, with_states},
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
    },
};

use super::ClientState;
use crate::{
    input::{Target, grabs::DetachGrab},
    outputs::send_scale,
    state::Aurora,
};

const LOCK_SURFACE_ROLE: &str = "ext_session_lock_surface_v1";

pub(crate) struct SessionLock {
    lock: ExtSessionLockV1,
    /// Held until every output has shown a frame hiding the session.
    pending: Option<SessionLocker>,
    /// The outputs that have shown one.
    hidden: Vec<Output>,
    surfaces: Vec<(Output, LockSurface)>,
}

/// Only the shell may lock the session, since whoever can lock it can unlock it.
pub(crate) fn lock_manager(display: &DisplayHandle) -> SessionLockManagerState {
    SessionLockManagerState::new::<Aurora, _>(display, |client: &Client| {
        client
            .get_data::<ClientState>()
            .is_some_and(ClientState::is_shell)
    })
}

impl Aurora {
    pub(crate) fn is_locked(&self) -> bool {
        self.lock.is_some()
    }

    /// The lock surfaces that are there, with their output.
    fn lock_surfaces(&self) -> impl Iterator<Item = (&Output, &LockSurface)> {
        self.lock
            .iter()
            .flat_map(|lock| &lock.surfaces)
            .filter(|(_, surface)| surface.alive())
            .map(|(output, surface)| (output, surface))
    }

    /// The lock surface that covers an output.
    pub(crate) fn lock_surface(&self, output: &Output) -> Option<WlSurface> {
        self.lock_surfaces()
            .find(|(other, _)| *other == output)
            .map(|(_, surface)| surface.wl_surface().clone())
    }

    pub(crate) fn is_lock_surface(&self, surface: &WlSurface) -> bool {
        self.lock_surfaces()
            .any(|(_, lock)| lock.wl_surface() == surface)
    }

    /// The lock surface at `location`.
    pub(crate) fn lock_target(&self, location: Point<f64, Logical>) -> Option<Target> {
        let output = self.output_at(location)?;
        let origin = self.output_geometry(&output)?.loc;
        let (surface, offset) = under_from_surface_tree(
            &self.lock_surface(&output)?,
            location - origin.to_f64(),
            (0, 0),
            WindowSurfaceType::ALL,
        )?;
        Some(Target::Lock(surface, (origin + offset).to_f64()))
    }

    /// Give the keyboard to the lock surface that `surface` is, or is part of.
    pub(crate) fn focus_lock_surface(&mut self, surface: &WlSurface) {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        let keyboard = self.seat.get_keyboard().unwrap();
        if self.is_lock_surface(&root) && keyboard.current_focus().as_ref() != Some(&root) {
            keyboard.set_focus(self, Some(root), SERIAL_COUNTER.next_serial());
        }
    }

    /// Whether an output still has to show a frame for a lock to be confirmed.
    pub(crate) fn is_lock_pending(&self) -> bool {
        self.lock
            .as_ref()
            .is_some_and(|lock| lock.pending.is_some())
    }

    /// An output has shown a frame without the session. The lock client is
    /// told that the session is hidden once all of them have.
    pub(crate) fn confirm_lock_on(&mut self, output: &Output) {
        let Some(lock) = self.lock.as_mut().filter(|lock| lock.pending.is_some()) else {
            return;
        };
        if !lock.hidden.contains(output) {
            lock.hidden.push(output.clone());
        }
        self.confirm_lock_if_hidden();
    }

    fn confirm_lock_if_hidden(&mut self) {
        let hidden = |lock: &SessionLock| {
            self.space.outputs().next().is_some()
                && self
                    .space
                    .outputs()
                    .all(|output| lock.hidden.contains(output))
        };
        if self.lock.as_ref().is_some_and(hidden) {
            self.confirm_lock();
        }
    }

    /// Tell the lock client that the session is hidden, on every output. To be
    /// called directly only when nothing of the session can be seen at all.
    pub(crate) fn confirm_lock(&mut self) {
        if let Some(locker) = self.lock.as_mut().and_then(|lock| lock.pending.take()) {
            locker.lock();
        }
    }

    /// Let a lock surface be committed without a buffer.
    ///
    /// Smithay keeps checking the surface after its lock surface role is destroyed,
    /// and disconnects the client. Qt does that commit when unlocking. The check
    /// cannot tell whether the role is still there, so the removal is ignored.
    pub(super) fn pre_commit_lock_surface(&mut self, surface: &WlSurface) {
        if get_role(surface) != Some(LOCK_SURFACE_ROLE) {
            return;
        }
        with_states(surface, |states| {
            let mut attributes = states.cached_state.get::<SurfaceAttributes>();
            let buffer = &mut attributes.pending().buffer;
            if matches!(buffer, Some(BufferAssignment::Removed)) {
                *buffer = None;
            }
        });
    }

    /// Make the lock surfaces follow the outputs: they cover theirs, and the
    /// keyboard does not stay on one that is gone.
    pub(crate) fn refresh_lock_outputs(&mut self) {
        let Some(lock) = self.lock.as_mut() else {
            return;
        };
        let space = &self.space;
        let is_on = |output: &Output| space.output_geometry(output).is_some();
        lock.surfaces.retain(|(output, _)| is_on(output));
        // One that is turned on again starts over
        lock.hidden.retain(is_on);
        for (output, surface) in self.lock_surfaces() {
            let size = surface.with_pending_state(|state| state.size);
            self.set_lock_surface_size(output, surface);
            if size != surface.with_pending_state(|state| state.size) {
                surface.send_configure();
            }
        }
        self.confirm_lock_if_hidden();
        self.ensure_lock_focus();
    }

    /// Give the keyboard to the lock surface of the output the user is at, or
    /// else to any, unless one has it.
    fn ensure_lock_focus(&mut self) {
        let keyboard = self.seat.get_keyboard().unwrap();
        if keyboard
            .current_focus()
            .is_some_and(|focus| self.is_lock_surface(&focus))
        {
            return;
        }
        let surface = self
            .active_output()
            .and_then(|output| self.lock_surface(&output))
            .or_else(|| {
                let (_, surface) = self.lock_surfaces().next()?;
                Some(surface.wl_surface().clone())
            });
        if surface.is_some() {
            keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        }
    }

    fn set_lock_surface_size(&self, output: &Output, surface: &LockSurface) {
        if let Some(geometry) = self.output_geometry(output) {
            let size = (geometry.size.w as u32, geometry.size.h as u32);
            surface.with_pending_state(|state| state.size = Some(size.into()));
        }
    }

    /// Take the input away from everything in the session.
    fn release_input(&mut self) {
        let serial = SERIAL_COUNTER.next_serial();
        let keyboard = self.seat.get_keyboard().unwrap();
        let pointer = self.seat.get_pointer().unwrap();
        keyboard.unset_grab(self);
        // Ending a grab directly would send the client what happened during it
        let detach = DetachGrab(GrabStartData {
            focus: None,
            button: 0,
            location: pointer.current_location(),
        });
        pointer.set_grab(self, detach, serial, Focus::Clear);
        pointer.frame(self);
        // Where the pointer goes once the grab ends
        self.move_pointer(pointer.current_location(), 0);
        pointer.unset_grab(self, serial, 0);
        self.seat.get_touch().unwrap().unset_grab(self);
        self.cancel_touches();

        keyboard.set_focus(self, None, serial);
        // Smithay does not report that the focus went away
        self.update_activation(None);
        self.wlr_toplevel_sync_all();

        self.reset_pointer();
    }

    /// Forget what the pointer was doing and find what is under it again.
    fn reset_pointer(&mut self) {
        self.pointer.reset();
        self.cursor_status = CursorImageStatus::default_named();
        self.dnd_icon = None;
        let location = self.seat.get_pointer().unwrap().current_location();
        self.move_pointer(location, 0);
    }
}

impl SessionLockHandler for Aurora {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock
    }

    fn lock(&mut self, confirmation: SessionLocker) {
        // Dropping the confirmation tells the client that it did not get the lock
        if self.lock.as_ref().is_some_and(|lock| lock.lock.is_alive()) {
            return;
        }
        if !self.is_locked() {
            // End what is in progress while it still may move the focus
            self.finish_switch();
            self.dismiss_popups();
            self.pending_popup_grab = None;
        }
        self.lock = Some(SessionLock {
            lock: confirmation.ext_session_lock().clone(),
            pending: Some(confirmation),
            hidden: Vec::new(),
            surfaces: Vec::new(),
        });
        self.layer_has_focus = false;
        self.release_input();
    }

    fn unlock(&mut self) {
        // Smithay also calls this for a lock that was never confirmed
        if self.lock.as_ref().is_none_or(|lock| lock.pending.is_some()) {
            return;
        }
        self.lock = None;
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        self.focus_topmost();
        self.refresh_layer_focus();
        self.reset_pointer();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let owned = self
            .lock
            .as_ref()
            .is_some_and(|lock| lock.lock.id().same_client_as(&surface.wl_surface().id()));
        let Some(output) =
            Output::from_resource(&output).filter(|output| self.output_geometry(output).is_some())
        else {
            return;
        };
        if !owned {
            return;
        }
        self.set_lock_surface_size(&output, &surface);
        output.enter(surface.wl_surface());
        send_scale(surface.wl_surface(), output.current_scale().integer_scale());
        let wl_surface = surface.wl_surface().clone();
        if let Some(lock) = self.lock.as_mut() {
            lock.surfaces.retain(|(other, _)| *other != output);
            lock.surfaces.push((output.clone(), surface));
        }
        // Where the user is, whichever comes first
        if self.active_output().as_ref() == Some(&output) {
            self.focus_lock_surface(&wl_surface);
        }
        self.ensure_lock_focus();
    }
}

delegate_session_lock!(Aurora);
