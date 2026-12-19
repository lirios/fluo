// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `keyboard-shortcuts-inhibit-unstable-v1`, with which virtual machines and
//! remote desktops get the desktop's shortcuts while they have the keyboard.
//!
//! Fluo grants it at once. The `restore-shortcuts` shortcut takes it back, and
//! gives it again.

use smithay::{
    delegate_keyboard_shortcuts_inhibit,
    wayland::keyboard_shortcuts_inhibit::{
        KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
        KeyboardShortcutsInhibitorSeat,
    },
};

use crate::state::Aurora;

impl KeyboardShortcutsInhibitHandler for Aurora {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.shortcuts_inhibit
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
    }
}

impl Aurora {
    /// The inhibitor of the surface with the keyboard, active or not
    pub(crate) fn focused_shortcuts_inhibitor(&self) -> Option<KeyboardShortcutsInhibitor> {
        let focus = self.seat.get_keyboard()?.current_focus()?;
        self.seat.keyboard_shortcuts_inhibitor_for_surface(&focus)
    }

    /// Whether the surface with the keyboard gets the desktop's shortcuts
    pub(crate) fn shortcuts_inhibited(&self) -> bool {
        !self.is_locked()
            && self
                .focused_shortcuts_inhibitor()
                .is_some_and(|inhibitor| inhibitor.is_active())
    }
}

delegate_keyboard_shortcuts_inhibit!(Aurora);
