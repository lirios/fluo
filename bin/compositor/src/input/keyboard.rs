// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keyboard events and window management shortcuts.

use smithay::{
    backend::input::{Event, InputBackend, KeyState, KeyboardKeyEvent},
    input::keyboard::{FilterResult, Keycode, Keysym, ModifiersState},
    utils::SERIAL_COUNTER,
};

use fluo_backlight::Step;

use super::{BackendRequest, PowerKey};
use crate::{
    state::Aurora,
    window::{Layout, Window},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    SwitchWindow { backwards: bool },
    Close,
    ToggleMaximized,
    ToggleFullscreen,
    Minimize,
    Restore,
    TileLeft,
    TileRight,
}

/// An in-progress window switch, which lasts while the modifier is held.
pub(crate) struct Switcher {
    /// Windows from the most to the least recently used.
    windows: Vec<Window>,
    selected: usize,
    /// Windows restored only to preview the selected one.
    previewed: Vec<Window>,
}

/// Linux key codes, which libinput reports and XKB offsets by 8
const KEY_POWER: u32 = 116;
const KEY_SLEEP: u32 = 142;
const KEY_SUSPEND: u32 = 205;
const KEY_POWER2: u32 = 0x164;
const XKB_OFFSET: u32 = 8;

/// The keys logind acts on, by key code as logind does, whatever the layout:
/// its suspend key is `KEY_SLEEP`, and its hibernate key `KEY_SUSPEND`.
fn power_key(code: Keycode) -> Option<PowerKey> {
    match code.raw().checked_sub(XKB_OFFSET)? {
        KEY_POWER | KEY_POWER2 => Some(PowerKey::Power),
        KEY_SLEEP => Some(PowerKey::Suspend),
        KEY_SUSPEND => Some(PowerKey::Hibernate),
        _ => None,
    }
}

/// Keys for what only the backend can do. Ctrl+Alt+F1 to F12 produce the
/// keysyms that switch virtual terminals.
fn backend_request(key: Keysym) -> Option<BackendRequest> {
    let vt = key.raw().wrapping_sub(Keysym::XF86_Switch_VT_1.raw());
    if vt < 12 {
        return Some(BackendRequest::SwitchVt(vt as i32 + 1));
    }
    match key {
        Keysym::XF86_MonBrightnessUp => Some(BackendRequest::Brightness(Step::Up)),
        Keysym::XF86_MonBrightnessDown => Some(BackendRequest::Brightness(Step::Down)),
        _ => None,
    }
}

fn shortcut(modifiers: &ModifiersState, key: Keysym) -> Option<Action> {
    let backwards = modifiers.shift;
    if modifiers.ctrl {
        return None;
    }
    if modifiers.alt && !modifiers.logo {
        return match key {
            Keysym::Tab => Some(Action::SwitchWindow { backwards }),
            Keysym::F4 => Some(Action::Close),
            _ => None,
        };
    }
    if modifiers.logo && !modifiers.alt {
        return match key {
            Keysym::Tab => Some(Action::SwitchWindow { backwards }),
            Keysym::q => Some(Action::Close),
            Keysym::f => Some(Action::ToggleFullscreen),
            Keysym::m => Some(Action::ToggleMaximized),
            Keysym::h => Some(Action::Minimize),
            Keysym::Up => Some(Action::ToggleMaximized),
            Keysym::Down => Some(Action::Restore),
            Keysym::Left => Some(Action::TileLeft),
            Keysym::Right => Some(Action::TileRight),
            _ => None,
        };
    }
    None
}

impl Aurora {
    pub(super) fn keyboard_key<B: InputBackend>(&mut self, event: B::KeyboardKeyEvent) {
        self.key(event.key_code(), event.state(), event.time_msec());
    }

    fn key(&mut self, code: Keycode, state: KeyState, time: u32) {
        let keyboard = self.seat.get_keyboard().unwrap();
        let action = keyboard.input::<Option<Action>, _>(
            self,
            code,
            state,
            SERIAL_COUNTER.next_serial(),
            time,
            |aurora, modifiers, handle| {
                // A client must not see the release of a key whose press it never got
                if state == KeyState::Released {
                    if !aurora.suppressed_keys.remove(&code) {
                        return FilterResult::Forward;
                    }
                    // How long the power button was held matters
                    if let Some(key) = power_key(code) {
                        aurora
                            .backend_requests
                            .push(BackendRequest::PowerKeyReleased(key));
                    }
                    return FilterResult::Intercept(None);
                }
                // The power keys work on the lock screen too. A key held down
                // asks once: its repeats arrive while it is still suppressed.
                if let Some(key) = power_key(code) {
                    if aurora.suppressed_keys.insert(code) {
                        aurora.backend_requests.push(BackendRequest::PowerKey(key));
                    }
                    return FilterResult::Intercept(None);
                }
                // Switching away and the backlight work on the lock screen too
                if let Some(request) = backend_request(handle.modified_sym()) {
                    aurora.suppressed_keys.insert(code);
                    aurora.backend_requests.push(request);
                    return FilterResult::Intercept(None);
                }
                // The lock screen and exclusive layer surfaces, such as launchers,
                // get every key
                if aurora.is_locked() || aurora.layer_has_focus {
                    return FilterResult::Forward;
                }
                match handle
                    .raw_latin_sym_or_raw_current_sym()
                    .and_then(|key| shortcut(modifiers, key))
                {
                    Some(action) => {
                        aurora.suppressed_keys.insert(code);
                        FilterResult::Intercept(Some(action))
                    }
                    None => FilterResult::Forward,
                }
            },
        );
        if let Some(action) = action.flatten() {
            self.perform(action);
        }

        let modifiers = keyboard.modifier_state();
        if !modifiers.alt && !modifiers.logo {
            self.finish_switch();
        }
    }

    /// Release every held key, because the releases go elsewhere once the nested
    /// window loses focus.
    pub(crate) fn release_all_keys(&mut self, time: u32) {
        let keyboard = self.seat.get_keyboard().unwrap();
        for code in keyboard.pressed_keys() {
            self.key(code, KeyState::Released, time);
        }
        self.finish_switch();
    }

    fn perform(&mut self, action: Action) {
        if let Action::SwitchWindow { backwards } = action {
            // An open launcher or menu would keep the keyboard
            self.dismiss_popups();
            self.switch_window(backwards);
            return;
        }
        let Some(window) = self.active_window() else {
            return;
        };
        match action {
            Action::SwitchWindow { .. } => {}
            Action::Close => self.close_window(&window),
            Action::ToggleMaximized => self.toggle_maximized(&window),
            Action::ToggleFullscreen => {
                let fullscreen = !window.is_fullscreen();
                self.set_fullscreen(&window, fullscreen);
            }
            Action::Minimize => self.minimize_window(&window),
            Action::Restore => {
                if window.is_fullscreen() {
                    self.set_fullscreen(&window, false);
                } else if window.state().layout != Layout::Floating {
                    self.set_layout(&window, Layout::Floating);
                } else {
                    self.minimize_window(&window);
                }
            }
            Action::TileLeft => self.set_layout(&window, Layout::TiledLeft),
            Action::TileRight => self.set_layout(&window, Layout::TiledRight),
        }
    }

    fn switch_window(&mut self, backwards: bool) {
        let mut switcher = match self.switcher.take() {
            Some(switcher) => switcher,
            None => Switcher {
                windows: self
                    .windows
                    .iter()
                    .rev()
                    .filter(|window| window.state().mapped)
                    .cloned()
                    .collect(),
                selected: 0,
                previewed: Vec::new(),
            },
        };
        let count = switcher.windows.len();
        if count == 0 {
            return;
        }
        // With nothing focused the most recently used window comes first
        let from_nothing = self.active_window().is_none();
        switcher.selected = if from_nothing {
            0
        } else if backwards {
            (switcher.selected + count - 1) % count
        } else {
            (switcher.selected + 1) % count
        };
        // Passing over a minimized window leaves it minimized
        for previewed in std::mem::take(&mut switcher.previewed) {
            self.hide_window(&previewed);
        }
        let window = switcher.windows[switcher.selected].clone();
        switcher.previewed = self.show_window(&window);
        self.switcher = Some(switcher);
    }

    pub(crate) fn finish_switch(&mut self) {
        if let Some(switcher) = self.switcher.take()
            && let Some(window) = switcher.windows.get(switcher.selected)
        {
            self.activate_window(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modifiers(alt: bool, logo: bool, shift: bool) -> ModifiersState {
        ModifiersState {
            alt,
            logo,
            shift,
            ..Default::default()
        }
    }

    #[test]
    fn alt_tab_switches_in_both_directions() {
        for shift in [false, true] {
            assert_eq!(
                shortcut(&modifiers(true, false, shift), Keysym::Tab),
                Some(Action::SwitchWindow { backwards: shift })
            );
        }
    }

    #[test]
    fn plain_keys_reach_clients() {
        for key in [Keysym::Tab, Keysym::q, Keysym::F4, Keysym::Left] {
            assert_eq!(shortcut(&modifiers(false, false, false), key), None);
        }
        assert_eq!(shortcut(&modifiers(true, false, false), Keysym::q), None);
    }

    #[test]
    fn power_keys_follow_logind_key_codes() {
        let code = |linux: u32| Keycode::new(linux + XKB_OFFSET);
        assert_eq!(power_key(code(116)), Some(PowerKey::Power));
        assert_eq!(power_key(code(0x164)), Some(PowerKey::Power));
        // Not the other way round
        assert_eq!(power_key(code(142)), Some(PowerKey::Suspend));
        assert_eq!(power_key(code(205)), Some(PowerKey::Hibernate));
        for linux in [0, 30, 59, 224, 225] {
            assert_eq!(power_key(code(linux)), None, "{linux}");
        }
        // Not a Linux key code at all
        assert_eq!(power_key(Keycode::new(3)), None);
    }

    #[test]
    fn console_and_brightness_keys_go_to_the_backend() {
        assert_eq!(
            backend_request(Keysym::XF86_Switch_VT_1),
            Some(BackendRequest::SwitchVt(1))
        );
        assert_eq!(
            backend_request(Keysym::XF86_Switch_VT_12),
            Some(BackendRequest::SwitchVt(12))
        );
        assert_eq!(
            backend_request(Keysym::XF86_MonBrightnessUp),
            Some(BackendRequest::Brightness(Step::Up))
        );
        assert_eq!(
            backend_request(Keysym::XF86_MonBrightnessDown),
            Some(BackendRequest::Brightness(Step::Down))
        );
        for key in [Keysym::F1, Keysym::XF86_Ungrab, Keysym::a] {
            assert_eq!(backend_request(key), None);
        }
    }

    #[test]
    fn control_combinations_reach_clients() {
        let mut held = modifiers(true, false, false);
        held.ctrl = true;
        assert_eq!(shortcut(&held, Keysym::Tab), None);
    }
}
