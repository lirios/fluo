// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! ext-session-lock. While locked, only the lock surface is drawn and takes input.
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
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1,
        wayland_server::{
            Client, DisplayHandle, Resource,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
        },
    },
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::{BufferAssignment, SurfaceAttributes, get_role, with_states},
        session_lock::{LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker},
    },
};

use super::ClientState;
use crate::{
    input::{Target, grabs::DetachGrab},
    state::Aurora,
};

const LOCK_SURFACE_ROLE: &str = "ext_session_lock_surface_v1";

pub(crate) struct SessionLock {
    lock: ExtSessionLockV1,
    /// Held until a frame hiding the session has been shown.
    pending: Option<SessionLocker>,
    surface: Option<LockSurface>,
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

    pub(crate) fn lock_surface(&self) -> Option<WlSurface> {
        let surface = self.lock.as_ref()?.surface.as_ref()?;
        surface.alive().then(|| surface.wl_surface().clone())
    }

    /// The lock surface at `location`, which covers the output.
    pub(crate) fn lock_target(&self, location: Point<f64, Logical>) -> Option<Target> {
        let origin = self.output_geometry()?.loc;
        let (surface, offset) = under_from_surface_tree(
            &self.lock_surface()?,
            location - origin.to_f64(),
            (0, 0),
            WindowSurfaceType::ALL,
        )?;
        Some(Target::Lock(surface, (origin + offset).to_f64()))
    }

    /// Tell the lock client that the session is hidden. To be called once a
    /// frame without the session has been shown.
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

    /// Make the lock surface cover the output.
    pub(crate) fn configure_lock_surface(&mut self) {
        let surface = self.lock.as_ref().and_then(|lock| lock.surface.as_ref());
        if let Some(surface) = surface.filter(|surface| surface.alive()) {
            self.set_lock_surface_size(surface);
            surface.send_configure();
        }
    }

    fn set_lock_surface_size(&self, surface: &LockSurface) {
        if let Some(geometry) = self.output_geometry() {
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
            surface: None,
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
        // There is a single output
        let Some(current) = self.space.outputs().next().cloned() else {
            return;
        };
        if !owned || !current.owns(&output) {
            return;
        }
        self.set_lock_surface_size(&surface);
        current.enter(surface.wl_surface());
        let wl_surface = surface.wl_surface().clone();
        if let Some(lock) = self.lock.as_mut() {
            lock.surface = Some(surface);
        }
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, Some(wl_surface), SERIAL_COUNTER.next_serial());
    }
}

delegate_session_lock!(Aurora);
