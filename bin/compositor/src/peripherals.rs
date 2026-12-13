// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the keyboard, mice and touchpads behave, from the
//! `io.liri.fluo.peripherals` settings. See docs/architecture/compositor.md.

use std::sync::{Arc, Mutex};

use settei::{backends::Watch, engine::SettingsEngine, value::Value};
use smithay::{
    input::keyboard::XkbConfig,
    reexports::{
        calloop::{
            LoopHandle,
            channel::{self, Channel, Sender},
        },
        input::{AccelProfile, ClickMethod, ScrollMethod, SendEventsMode, TapButtonMap},
    },
};

use crate::{runtime::Runtime, state::Aurora};

const KEYBOARD: &str = "io.liri.fluo.peripherals.keyboard";
const MOUSE: &str = "io.liri.fluo.peripherals.mouse";
const TOUCHPAD: &str = "io.liri.fluo.peripherals.touchpad";

/// The names XKB makes a keymap from. An empty one is the default of
/// libxkbcommon, which the `XKB_DEFAULT_*` variables can change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Keymap {
    rules: String,
    model: String,
    layout: String,
    variant: String,
    options: String,
}

impl Keymap {
    fn xkb_config(&self) -> XkbConfig<'_> {
        XkbConfig {
            rules: &self.rules,
            model: &self.model,
            layout: &self.layout,
            variant: &self.variant,
            options: Some(self.options.clone()).filter(|options| !options.is_empty()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Keyboard {
    /// Repeats per second, as Wayland wants them; 0 is no repeat
    repeat_rate: i32,
    /// In milliseconds
    repeat_delay: i32,
    keymap: Keymap,
}

/// What mice and touchpads have in common. `None` is what the device
/// prefers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pointer {
    pub(crate) speed: f64,
    pub(crate) accel_profile: Option<AccelProfile>,
    pub(crate) natural_scroll: bool,
    pub(crate) left_handed: bool,
    pub(crate) middle_emulation: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Touchpad {
    pub(crate) pointer: Pointer,
    pub(crate) send_events: SendEventsMode,
    pub(crate) tap: bool,
    pub(crate) tap_button_map: Option<TapButtonMap>,
    pub(crate) tap_drag: bool,
    pub(crate) tap_drag_lock: bool,
    pub(crate) disable_while_typing: bool,
    pub(crate) scroll_method: Option<ScrollMethod>,
    pub(crate) click_method: Option<ClickMethod>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pointers {
    pub(crate) mouse: Pointer,
    pub(crate) touchpad: Touchpad,
}

/// The values of one schema. A value that is not valid gives the schema's
/// default, so reading fails only when the schema is not the one expected.
struct Reader<'a>(&'a SettingsEngine);

impl Reader<'_> {
    fn value(&self, key: &str) -> Result<Value, String> {
        self.0.get(key).map_err(|error| format!("{key}: {error}"))
    }

    fn flag(&self, key: &str) -> Result<bool, String> {
        match self.value(key)? {
            Value::Bool(value) => Ok(value),
            _ => Err(format!("{key}: not a boolean")),
        }
    }

    fn number(&self, key: &str) -> Result<u32, String> {
        match self.value(key)? {
            Value::Uint32(value) => Ok(value),
            _ => Err(format!("{key}: not an unsigned number")),
        }
    }

    fn double(&self, key: &str) -> Result<f64, String> {
        match self.value(key)? {
            Value::Double(value) => Ok(value),
            _ => Err(format!("{key}: not a number")),
        }
    }

    fn string(&self, key: &str) -> Result<String, String> {
        match self.value(key)? {
            // XKB takes C strings
            Value::String(value) => Ok(value.replace('\0', "")),
            _ => Err(format!("{key}: not a string")),
        }
    }

    fn list(&self, key: &str) -> Result<Vec<String>, String> {
        match self.value(key)? {
            Value::StringArray(list) => Ok(list.iter().map(|v| v.replace('\0', "")).collect()),
            _ => Err(format!("{key}: not a list")),
        }
    }

    /// An enum key, as what `parse` makes of its nick
    fn nick<T>(&self, key: &str, parse: fn(&str) -> Option<T>) -> Result<T, String> {
        let nick = self.string(key)?;
        parse(&nick).ok_or_else(|| format!("{key}: unknown value {nick}"))
    }
}

fn accel_profile(nick: &str) -> Option<Option<AccelProfile>> {
    Some(match nick {
        "default" => None,
        "flat" => Some(AccelProfile::Flat),
        "adaptive" => Some(AccelProfile::Adaptive),
        _ => return None,
    })
}

fn send_events(nick: &str) -> Option<SendEventsMode> {
    Some(match nick {
        "enabled" => SendEventsMode::ENABLED,
        "disabled" => SendEventsMode::DISABLED,
        "disabled-on-external-mouse" => SendEventsMode::DISABLED_ON_EXTERNAL_MOUSE,
        _ => return None,
    })
}

fn tap_button_map(nick: &str) -> Option<Option<TapButtonMap>> {
    Some(match nick {
        "default" => None,
        "left-right-middle" => Some(TapButtonMap::LeftRightMiddle),
        "left-middle-right" => Some(TapButtonMap::LeftMiddleRight),
        _ => return None,
    })
}

fn scroll_method(nick: &str) -> Option<Option<ScrollMethod>> {
    Some(match nick {
        "default" => None,
        "two-finger" => Some(ScrollMethod::TwoFinger),
        "edge" => Some(ScrollMethod::Edge),
        "none" => Some(ScrollMethod::NoScroll),
        _ => return None,
    })
}

fn click_method(nick: &str) -> Option<Option<ClickMethod>> {
    Some(match nick {
        "default" => None,
        "areas" => Some(ClickMethod::ButtonAreas),
        "fingers" => Some(ClickMethod::Clickfinger),
        _ => return None,
    })
}

impl Keyboard {
    fn read(engine: &SettingsEngine) -> Result<Keyboard, String> {
        let settings = Reader(engine);
        let rate = settings.number("repeat-rate")?;
        let repeat_rate = if settings.flag("repeat")? {
            i32::try_from(rate).unwrap_or(i32::MAX)
        } else {
            0
        };
        let delay = settings.number("repeat-delay")?;
        let rules = settings.list("rules")?;
        Ok(Keyboard {
            repeat_rate,
            repeat_delay: i32::try_from(delay).unwrap_or(i32::MAX),
            keymap: Keymap {
                rules: rules
                    .into_iter()
                    .find(|r| !r.is_empty())
                    .unwrap_or_default(),
                model: settings.string("model")?,
                layout: settings.list("layouts")?.join(","),
                variant: settings.list("variants")?.join(","),
                options: settings.list("options")?.join(","),
            },
        })
    }
}

impl Pointer {
    fn read(engine: &SettingsEngine) -> Result<Pointer, String> {
        let settings = Reader(engine);
        Ok(Pointer {
            speed: settings.double("speed")?,
            accel_profile: settings.nick("accel-profile", accel_profile)?,
            natural_scroll: settings.flag("natural-scroll")?,
            left_handed: settings.flag("left-handed")?,
            middle_emulation: settings.flag("middle-click-emulation")?,
        })
    }
}

impl Touchpad {
    fn read(engine: &SettingsEngine) -> Result<Touchpad, String> {
        let settings = Reader(engine);
        Ok(Touchpad {
            pointer: Pointer::read(engine)?,
            send_events: settings.nick("send-events", send_events)?,
            tap: settings.flag("tap-to-click")?,
            tap_button_map: settings.nick("tap-button-map", tap_button_map)?,
            tap_drag: settings.flag("tap-and-drag")?,
            tap_drag_lock: settings.flag("tap-and-drag-lock")?,
            disable_while_typing: settings.flag("disable-while-typing")?,
            scroll_method: settings.nick("scroll-method", scroll_method)?,
            click_method: settings.nick("click-method", click_method)?,
        })
    }
}

/// The settings of a schema, which tell when they change for as long as they
/// are held
struct Watched {
    engine: SettingsEngine,
    _watch: Watch,
}

impl Watched {
    fn new(engine: SettingsEngine, changes: Sender<()>) -> Result<Watched, String> {
        // May be called from any thread, and must not block
        let changes = Mutex::new(changes);
        let watch = engine
            .watch(Arc::new(move |_key: &str| {
                let _ = changes.lock().unwrap().send(());
            }))
            .map_err(|error| error.to_string())?;
        Ok(Watched {
            engine,
            _watch: watch,
        })
    }
}

fn open(schema: &str) -> Result<SettingsEngine, String> {
    SettingsEngine::new(schema, None).map_err(|error| error.to_string())
}

/// The mouse and touchpad settings, which only the tty backend needs: nested,
/// the devices belong to the host desktop.
pub(crate) struct PointerSettings {
    mouse: Watched,
    touchpad: Watched,
}

impl PointerSettings {
    /// Opens the settings, and reads them. Changes come through the channel,
    /// for [`PointerSettings::read`] to read again.
    pub(crate) fn load() -> Result<(PointerSettings, Pointers, Channel<()>), String> {
        Self::with_engines(open(MOUSE)?, open(TOUCHPAD)?)
    }

    fn with_engines(
        mouse: SettingsEngine,
        touchpad: SettingsEngine,
    ) -> Result<(PointerSettings, Pointers, Channel<()>), String> {
        let (sender, changes) = channel::channel();
        let settings = PointerSettings {
            mouse: Watched::new(mouse, sender.clone())?,
            touchpad: Watched::new(touchpad, sender)?,
        };
        let pointers = settings.read()?;
        Ok((settings, pointers, changes))
    }

    pub(crate) fn read(&self) -> Result<Pointers, String> {
        Ok(Pointers {
            mouse: Pointer::read(&self.mouse.engine)?,
            touchpad: Touchpad::read(&self.touchpad.engine)?,
        })
    }
}

/// Reads the keyboard settings, and reads them again when they change.
/// Without the installed schema the keyboard stays as it started.
pub(crate) fn watch_keyboard<B: 'static>(handle: &LoopHandle<'_, Runtime<B>>, aurora: &mut Aurora) {
    let (sender, changes) = channel::channel();
    let loaded = open(KEYBOARD)
        .and_then(|engine| Watched::new(engine, sender))
        .and_then(|settings| Ok((Keyboard::read(&settings.engine)?, settings)));
    let (keyboard, settings) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("The keyboard settings could not be read: {error}");
            return;
        }
    };
    aurora.configure_keyboard(&keyboard);
    let source = handle.insert_source(changes, move |event, _, runtime| {
        if let channel::Event::Msg(()) = event {
            match Keyboard::read(&settings.engine) {
                Ok(keyboard) => runtime.aurora.configure_keyboard(&keyboard),
                Err(error) => eprintln!("Keeping the keyboard settings as they were: {error}"),
            }
        }
    });
    if let Err(error) = source {
        eprintln!("The keyboard will not follow the settings: {error}");
    }
}

impl Aurora {
    /// Applies the settings to the seat's keyboard. A keymap that XKB cannot
    /// make, such as of an unknown layout, leaves the current one.
    pub(crate) fn configure_keyboard(&mut self, settings: &Keyboard) {
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.change_repeat_info(settings.repeat_rate, settings.repeat_delay);
        // A new keymap forgets Caps Lock and the current layout, so only when
        // it differs
        if settings.keymap == self.keymap {
            return;
        }
        match keyboard.set_xkb_config(self, settings.keymap.xkb_config()) {
            Ok(()) => self.keymap = settings.keymap.clone(),
            Err(error) => eprintln!("Keeping the keyboard layout: {error:?}"),
        }
    }
}

/// The schema as installed, with settings that live in memory
#[cfg(test)]
fn test_engine(schema: &str) -> SettingsEngine {
    let schemas = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
    let schemas = settei::schema::CompiledSchemas::compile_dir(schemas, true).unwrap();
    let backend = Arc::new(settei::backends::MemoryBackend::default());
    SettingsEngine::with_backend(&schemas, schema, None, backend).unwrap()
}

/// The keyboard of the schema's defaults, but for the values given here
#[cfg(test)]
impl Keyboard {
    pub(crate) fn installed(choices: &[(&str, Value)]) -> Keyboard {
        let engine = test_engine(KEYBOARD);
        for (key, value) in choices {
            engine.set(key, value).unwrap();
        }
        Keyboard::read(&engine).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use smithay::reexports::calloop::EventLoop;

    use super::*;

    fn pointers() -> (PointerSettings, Pointers, Channel<()>) {
        PointerSettings::with_engines(test_engine(MOUSE), test_engine(TOUCHPAD)).unwrap()
    }

    fn set(watched: &Watched, key: &str, value: Value) {
        watched.engine.set(key, &value).unwrap();
    }

    fn list(values: &[&str]) -> Value {
        Value::StringArray(values.iter().map(|&v| v.to_owned()).collect())
    }

    #[test]
    fn the_schema_has_the_keyboard_defaults() {
        assert_eq!(
            Keyboard::installed(&[]),
            Keyboard {
                repeat_rate: 25,
                repeat_delay: 400,
                keymap: Keymap::default(),
            }
        );
    }

    #[test]
    fn keyboard_settings_become_repeats_and_xkb_names() {
        let keyboard = Keyboard::installed(&[
            ("repeat-rate", Value::Uint32(30)),
            ("repeat-delay", Value::Uint32(250)),
            ("model", Value::String("pc105".into())),
            ("layouts", list(&["us", "it"])),
            ("variants", list(&["", "winkeys"])),
            ("options", list(&["grp:alt_shift_toggle", "caps:escape"])),
            ("rules", list(&["", "evdev"])),
        ]);
        assert_eq!(keyboard.repeat_rate, 30);
        assert_eq!(keyboard.repeat_delay, 250);
        assert_eq!(
            keyboard.keymap,
            Keymap {
                rules: "evdev".into(),
                model: "pc105".into(),
                layout: "us,it".into(),
                variant: ",winkeys".into(),
                options: "grp:alt_shift_toggle,caps:escape".into(),
            }
        );
        let off = Keyboard::installed(&[("repeat", Value::Bool(false))]);
        assert_eq!(off.repeat_rate, 0);
    }

    #[test]
    fn the_schema_has_the_pointer_defaults() {
        let pointer = Pointer {
            speed: 0.0,
            accel_profile: None,
            natural_scroll: false,
            left_handed: false,
            middle_emulation: false,
        };
        assert_eq!(
            pointers().1,
            Pointers {
                mouse: pointer,
                touchpad: Touchpad {
                    pointer: Pointer {
                        natural_scroll: true,
                        ..pointer
                    },
                    send_events: SendEventsMode::ENABLED,
                    tap: true,
                    tap_button_map: None,
                    tap_drag: true,
                    tap_drag_lock: false,
                    disable_while_typing: true,
                    scroll_method: None,
                    click_method: None,
                },
            }
        );
    }

    #[test]
    fn every_choice_of_the_schema_is_known() {
        let touchpad = test_engine(TOUCHPAD);
        let choices = |key: &str| touchpad.key(key).unwrap().choices.clone().unwrap();
        for nick in choices("accel-profile") {
            assert!(accel_profile(&nick).is_some(), "{nick}");
        }
        for nick in choices("send-events") {
            assert!(send_events(&nick).is_some(), "{nick}");
        }
        for nick in choices("tap-button-map") {
            assert!(tap_button_map(&nick).is_some(), "{nick}");
        }
        for nick in choices("scroll-method") {
            assert!(scroll_method(&nick).is_some(), "{nick}");
        }
        for nick in choices("click-method") {
            assert!(click_method(&nick).is_some(), "{nick}");
        }
    }

    #[test]
    fn changes_of_both_schemas_are_reported_and_read_again() {
        let (settings, _, changes) = pointers();
        let mut event_loop = EventLoop::<u32>::try_new().unwrap();
        event_loop
            .handle()
            .insert_source(changes, |event, _, changed| {
                if let channel::Event::Msg(()) = event {
                    *changed += 1;
                }
            })
            .unwrap();
        let mut changed = 0;
        set(&settings.mouse, "speed", Value::Double(0.5));
        event_loop
            .dispatch(Duration::from_millis(100), &mut changed)
            .unwrap();
        assert!(changed > 0);
        let before = changed;
        set(
            &settings.touchpad,
            "scroll-method",
            Value::String("edge".into()),
        );
        event_loop
            .dispatch(Duration::from_millis(100), &mut changed)
            .unwrap();
        assert!(changed > before);
        let pointers = settings.read().unwrap();
        assert_eq!(pointers.mouse.speed, 0.5);
        assert_eq!(pointers.touchpad.scroll_method, Some(ScrollMethod::Edge));
    }
}
