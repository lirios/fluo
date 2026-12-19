// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the desktop's shortcuts do, and the keys that fire them, from the
//! `io.liri.fluo.keybindings` settings. See docs/architecture/keybindings.md.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use settei::{
    backends::Watch,
    engine::{EngineError, SettingsEngine},
    value::Value,
};
use smithay::{
    input::keyboard::{Keysym, ModifiersState, xkb},
    reexports::calloop::{
        LoopHandle,
        channel::{self, Channel},
    },
};

use crate::{runtime::Runtime, state::Aurora};

const SCHEMA: &str = "io.liri.fluo.keybindings";

/// What the compositor does by itself
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    SwitchWindow {
        backwards: bool,
    },
    Close,
    ToggleMaximized,
    ToggleFullscreen,
    Maximize,
    Unmaximize,
    Minimize,
    TileLeft,
    TileRight,
    /// Takes the shortcuts back from an application that inhibits them, or
    /// gives them to it again
    RestoreShortcuts,
}

/// Who acts on a shortcut
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Compositor(Action),
    /// The shell, which is told the name of the key
    Shell,
}

/// A key of the schema that something implements
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Binding {
    pub(crate) name: &'static str,
    pub(crate) target: Target,
}

const fn compositor(name: &'static str, action: Action) -> Binding {
    Binding {
        name,
        target: Target::Compositor(action),
    }
}

const fn shell(name: &'static str) -> Binding {
    Binding {
        name,
        target: Target::Shell,
    }
}

/// Every key that does something, and what acts on it. The other keys of the
/// schema are not listed, so that their triggers reach applications.
static BINDINGS: &[Binding] = &[
    compositor("switch-windows", Action::SwitchWindow { backwards: false }),
    compositor(
        "switch-windows-backward",
        Action::SwitchWindow { backwards: true },
    ),
    compositor("close", Action::Close),
    compositor("toggle-maximized", Action::ToggleMaximized),
    compositor("toggle-fullscreen", Action::ToggleFullscreen),
    compositor("maximize", Action::Maximize),
    compositor("unmaximize", Action::Unmaximize),
    compositor("minimize", Action::Minimize),
    compositor("tile-left", Action::TileLeft),
    compositor("tile-right", Action::TileRight),
    compositor("restore-shortcuts", Action::RestoreShortcuts),
    shell("main-menu"),
    shell("lock-screen"),
    shell("power-off"),
    shell("volume-mute"),
    shell("volume-up"),
    shell("volume-down"),
    shell("media-play"),
    shell("media-previous"),
    shell("media-next"),
];

/// The modifiers of a trigger. Caps Lock and Num Lock are not among them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Modifiers {
    logo: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

impl From<&ModifiersState> for Modifiers {
    fn from(state: &ModifiersState) -> Modifiers {
        Modifiers {
            logo: state.logo,
            ctrl: state.ctrl,
            alt: state.alt,
            shift: state.shift,
        }
    }
}

impl Modifiers {
    /// Whether one of these is still held down. Shift does not count: it
    /// changes what a shortcut does, such as the direction of a window switch.
    pub(crate) fn any_held(self, state: &ModifiersState) -> bool {
        (self.logo && state.logo) || (self.ctrl && state.ctrl) || (self.alt && state.alt)
    }
}

/// The keys that fire a shortcut, written such as `Super+Shift+Tab`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Trigger {
    modifiers: Modifiers,
    key: Keysym,
}

impl Trigger {
    /// Modifiers and one XKB keysym name, joined by `+`. Names are
    /// case-sensitive.
    fn parse(text: &str) -> Option<Trigger> {
        let mut tokens = text.split('+');
        let name = tokens.next_back()?;
        let mut modifiers = Modifiers::default();
        for token in tokens {
            match token {
                "Super" => modifiers.logo = true,
                "Ctrl" => modifiers.ctrl = true,
                "Alt" => modifiers.alt = true,
                "Shift" => modifiers.shift = true,
                _ => return None,
            }
        }
        // XKB takes a C string
        if name.contains('\0') {
            return None;
        }
        let key = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS);
        // Keys are matched as typed without Shift, so never as a capital
        if key == Keysym::NoSymbol || key.key_char().is_some_and(char::is_uppercase) {
            return None;
        }
        Some(Trigger { modifiers, key })
    }
}

/// What the settings say about a key
#[derive(Default)]
struct Configured {
    /// The triggers that the user chose
    user: Option<Vec<String>>,
    /// The schema's, which a distribution may have overridden
    default: Vec<String>,
}

/// The triggers, and what each one fires: none until the settings are read
#[derive(Default)]
pub(crate) struct Bindings(HashMap<Trigger, &'static Binding>);

impl Bindings {
    /// What the user chose comes first, so that it beats the default of
    /// another key. A key whose value cannot be used keeps its default.
    fn new(configured: impl Fn(&str) -> Configured) -> Bindings {
        let mut bindings = Bindings::default();
        let mut chosen = HashSet::new();
        for binding in BINDINGS {
            if let Some(triggers) = configured(binding.name).user
                && bindings.claim(binding, &triggers)
            {
                chosen.insert(binding.name);
            }
        }
        for binding in BINDINGS.iter().filter(|b| !chosen.contains(b.name)) {
            for text in &configured(binding.name).default {
                match Trigger::parse(text) {
                    Some(trigger) => {
                        bindings.0.entry(trigger).or_insert(binding);
                    }
                    None => eprintln!("Ignoring the default of {}: {text}", binding.name),
                }
            }
        }
        bindings
    }

    /// Takes the triggers that the user chose for `binding`, all of them or
    /// none
    fn claim(&mut self, binding: &'static Binding, triggers: &[String]) -> bool {
        let mut parsed = Vec::with_capacity(triggers.len());
        for text in triggers {
            let Some(trigger) = Trigger::parse(text) else {
                eprintln!(
                    "Using the default of the keybinding {}: {text} is not a trigger",
                    binding.name
                );
                return false;
            };
            if let Some(other) = self.0.get(&trigger)
                && other.name != binding.name
            {
                eprintln!(
                    "Using the default of the keybinding {}: {text} is already {}",
                    binding.name, other.name
                );
                return false;
            }
            parsed.push(trigger);
        }
        self.0
            .extend(parsed.into_iter().map(|trigger| (trigger, binding)));
        true
    }

    /// What the key fires with exactly these modifiers
    pub(crate) fn get(&self, modifiers: Modifiers, key: Keysym) -> Option<&'static Binding> {
        self.0.get(&Trigger { modifiers, key }).copied()
    }

    fn read(engine: &SettingsEngine) -> Bindings {
        let list = |value| match value {
            Value::StringArray(list) => Some(list),
            _ => None,
        };
        Bindings::new(|name| {
            // An older schema may not have the key yet
            let user = engine.user_value(name).unwrap_or_else(|error| {
                eprintln!("Could not read the keybinding {name}: {error}");
                None
            });
            Configured {
                user: user.and_then(list),
                default: engine
                    .key(name)
                    .ok()
                    .and_then(|key| list(key.default_for(None).clone()))
                    .unwrap_or_default(),
            }
        })
    }
}

/// The settings, which tell when they change for as long as they are held
struct Settings {
    engine: SettingsEngine,
    _watch: Watch,
}

impl Settings {
    /// Watches the settings. Changes come through the channel, for
    /// [`Bindings::read`] to read again.
    fn new(engine: SettingsEngine) -> Result<(Settings, Channel<()>), EngineError> {
        let (sender, changes) = channel::channel();
        // May be called from any thread, and must not block
        let sender = Mutex::new(sender);
        let watch = engine.watch(Arc::new(move |_key: &str| {
            let _ = sender.lock().unwrap().send(());
        }))?;
        Ok((
            Settings {
                engine,
                _watch: watch,
            },
            changes,
        ))
    }
}

/// Reads the keybindings, and reads them again when they change. Without the
/// installed schema only the hardwired keys work.
pub(crate) fn watch<B: 'static>(handle: &LoopHandle<'_, Runtime<B>>, aurora: &mut Aurora) {
    let loaded = SettingsEngine::new(SCHEMA, None).and_then(Settings::new);
    let (settings, changes) = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("No keyboard shortcuts, as the keybindings could not be read: {error}");
            return;
        }
    };
    aurora.bindings = Bindings::read(&settings.engine);
    let source = handle.insert_source(changes, move |event, _, runtime| {
        if let channel::Event::Msg(()) = event {
            runtime.aurora.bindings = Bindings::read(&settings.engine);
        }
    });
    if let Err(error) = source {
        eprintln!("Keybindings will not follow the settings: {error}");
    }
}

/// The schema as installed, with settings that live in memory
#[cfg(test)]
fn test_engine() -> SettingsEngine {
    let schemas = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
    let schemas = settei::schema::CompiledSchemas::compile_dir(schemas, true).unwrap();
    let backend = Arc::new(settei::backends::MemoryBackend::default());
    SettingsEngine::with_backend(&schemas, SCHEMA, None, backend).unwrap()
}

#[cfg(test)]
impl Bindings {
    /// The schema's, but for one trigger of each key given here, as a user
    /// would choose it
    pub(crate) fn installed(choices: &[(&str, &str)]) -> Bindings {
        let engine = test_engine();
        for (key, trigger) in choices {
            let triggers = Value::StringArray(vec![(*trigger).to_owned()]);
            engine.set(key, &triggers).unwrap();
        }
        Bindings::read(&engine)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use smithay::reexports::calloop::EventLoop;

    use super::*;

    fn set(engine: &SettingsEngine, key: &str, triggers: &[&str]) {
        let triggers = triggers.iter().map(|&t| t.to_owned()).collect();
        engine.set(key, &Value::StringArray(triggers)).unwrap();
    }

    /// The name of the key that `trigger` fires
    fn fires(bindings: &Bindings, trigger: &str) -> Option<&'static str> {
        let trigger = Trigger::parse(trigger).unwrap();
        bindings
            .get(trigger.modifiers, trigger.key)
            .map(|binding| binding.name)
    }

    #[test]
    fn triggers_are_modifiers_and_a_keysym_name() {
        let trigger = |logo, ctrl, alt, shift, key| {
            Some(Trigger {
                modifiers: Modifiers {
                    logo,
                    ctrl,
                    alt,
                    shift,
                },
                key,
            })
        };
        assert_eq!(
            Trigger::parse("Super+Ctrl+Alt+Shift+Tab"),
            trigger(true, true, true, true, Keysym::Tab)
        );
        assert_eq!(
            Trigger::parse("XF86AudioMute"),
            trigger(false, false, false, false, Keysym::XF86_AudioMute)
        );
        assert_eq!(
            Trigger::parse("Super+d"),
            trigger(true, false, false, false, Keysym::d)
        );
        for wrong in [
            "",
            "Super",
            "Super+",
            "+a",
            "Meta+a",
            "super+a",
            "Super+D",
            "Super+Space",
            "a+Super",
            "Super+nosuchkey",
            "Super+a\0",
        ] {
            assert_eq!(Trigger::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn every_binding_is_a_list_of_the_schema() {
        let engine = test_engine();
        for binding in BINDINGS {
            let default = engine.key(binding.name).unwrap().default_for(None);
            assert!(matches!(default, Value::StringArray(_)), "{}", binding.name);
        }
    }

    #[test]
    fn every_default_of_the_schema_is_a_trigger_of_one_key() {
        let engine = test_engine();
        let mut seen = HashMap::new();
        for (name, key) in &engine.schema().keys {
            let Value::StringArray(triggers) = key.default_for(None) else {
                panic!("{name} is not a list");
            };
            for text in triggers {
                let trigger = Trigger::parse(text);
                assert!(trigger.is_some(), "{name}: {text}");
                assert_eq!(seen.insert(trigger, name), None, "{name}: {text}");
            }
        }
    }

    #[test]
    fn nothing_is_bound_before_the_settings_are_read() {
        assert_eq!(fires(&Bindings::default(), "Alt+Tab"), None);
    }

    #[test]
    fn keys_that_nothing_implements_fire_nothing() {
        let bindings = Bindings::installed(&[]);
        assert_eq!(fires(&bindings, "Print"), None);
        assert_eq!(fires(&bindings, "Super+d"), None);
    }

    #[test]
    fn the_user_replaces_the_default() {
        let engine = test_engine();
        set(&engine, "close", &["Super+w"]);
        set(&engine, "minimize", &[]);
        let bindings = Bindings::read(&engine);
        assert_eq!(fires(&bindings, "Super+w"), Some("close"));
        assert_eq!(fires(&bindings, "Super+q"), None);
        assert_eq!(fires(&bindings, "Alt+F4"), None);
        // An empty list unbinds
        assert_eq!(fires(&bindings, "Super+h"), None);
        assert_eq!(fires(&bindings, "Super+f"), Some("toggle-fullscreen"));
    }

    #[test]
    fn the_user_beats_the_default_of_another_key() {
        let engine = test_engine();
        // Before close in the table, and after it
        set(&engine, "switch-windows", &["Alt+F4"]);
        set(&engine, "lock-screen", &["Super+q"]);
        let bindings = Bindings::read(&engine);
        assert_eq!(fires(&bindings, "Alt+F4"), Some("switch-windows"));
        assert_eq!(fires(&bindings, "Super+q"), Some("lock-screen"));
        assert_eq!(fires(&bindings, "Super+l"), None);
    }

    #[test]
    fn a_value_that_cannot_be_used_keeps_the_default() {
        let engine = test_engine();
        set(&engine, "close", &["Super+w", "Super+Nope"]);
        set(&engine, "minimize", &["Super+x", "Super+x"]);
        // Taken by minimize already
        set(&engine, "tile-left", &["Super+x"]);
        let bindings = Bindings::read(&engine);
        assert_eq!(fires(&bindings, "Super+w"), None);
        assert_eq!(fires(&bindings, "Super+q"), Some("close"));
        assert_eq!(fires(&bindings, "Super+x"), Some("minimize"));
        assert_eq!(fires(&bindings, "Super+Left"), Some("tile-left"));
    }

    #[test]
    fn a_change_is_reported_and_read() {
        let engine = test_engine();
        let (settings, changes) = Settings::new(engine).unwrap();
        let mut event_loop = EventLoop::<bool>::try_new().unwrap();
        event_loop
            .handle()
            .insert_source(changes, |event, _, changed| {
                *changed |= matches!(event, channel::Event::Msg(()));
            })
            .unwrap();
        set(&settings.engine, "close", &["Super+w"]);
        let mut changed = false;
        event_loop
            .dispatch(Duration::from_secs(5), &mut changed)
            .unwrap();
        assert!(changed);
        let bindings = Bindings::read(&settings.engine);
        assert_eq!(fires(&bindings, "Super+w"), Some("close"));
    }
}
