// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the power keys and the lid do, and what happens to a user who stays
//! away, from the `io.liri.fluo.power` settings. See
//! docs/architecture/compositor.md.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use fluo_logind::power::Action;
use settei::{backends::Watch, engine::SettingsEngine, value::Value};
use smithay::reexports::calloop::channel::{self, Channel};

use crate::{idle::Stage, input::PowerKey, logind::Request};

const SCHEMA: &str = "io.liri.fluo.power";

/// Where the kernel lists the power supplies
pub(crate) const POWER_SUPPLY: &str = "/sys/class/power_supply";

/// How long the shell has to say that it showed the power menu, before the
/// compositor suspends instead
pub(crate) const POWER_MENU_TIMEOUT: Duration = Duration::from_secs(2);

/// How long the power button is held down to be a long press, as in logind
pub(crate) const LONG_PRESS: Duration = Duration::from_secs(5);

/// When the session counts as idle if neither the screen blanks nor locks
const IDLE_HINT_DELAY: Duration = Duration::from_secs(300);

/// How long before blanking the screen dims, or half the time to blanking if
/// that is shorter
const DIM_BEFORE_BLANK: Duration = Duration::from_secs(30);

/// How long until looking again whether to suspend, when something was in the
/// way
pub(crate) const SUSPEND_RETRY: Duration = Duration::from_secs(60);

/// What pressing the power button does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PowerButton {
    /// Asks what to do
    Interactive,
    Suspend,
    Hibernate,
    PowerOff,
    Nothing,
}

impl PowerButton {
    fn parse(nick: &str) -> Option<PowerButton> {
        Some(match nick {
            "interactive" => PowerButton::Interactive,
            "suspend" => PowerButton::Suspend,
            "hibernate" => PowerButton::Hibernate,
            "power-off" => PowerButton::PowerOff,
            "nothing" => PowerButton::Nothing,
            _ => return None,
        })
    }
}

/// What holding the power button down does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LongPress {
    Nothing,
    Suspend,
    Hibernate,
    PowerOff,
}

impl LongPress {
    fn parse(nick: &str) -> Option<LongPress> {
        Some(match nick {
            "nothing" => LongPress::Nothing,
            "suspend" => LongPress::Suspend,
            "hibernate" => LongPress::Hibernate,
            "power-off" => LongPress::PowerOff,
            _ => return None,
        })
    }

    fn request(self) -> Option<Request> {
        match self {
            LongPress::Nothing => None,
            LongPress::Suspend => Some(Request::Power(Action::Suspend)),
            LongPress::Hibernate => Some(Request::Power(Action::Hibernate)),
            LongPress::PowerOff => Some(Request::Power(Action::PowerOff)),
        }
    }
}

/// What closing the lid does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LidClose {
    Suspend,
    Hibernate,
    /// Locks the screen, which the shell does when logind asks the session to
    Lock,
    Nothing,
}

impl LidClose {
    fn parse(nick: &str) -> Option<LidClose> {
        Some(match nick {
            "suspend" => LidClose::Suspend,
            "hibernate" => LidClose::Hibernate,
            "lock" => LidClose::Lock,
            "nothing" => LidClose::Nothing,
            _ => return None,
        })
    }
}

/// What a key does
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Asks logind
    Logind(Request),
    /// Asks the shell to show the power choices
    PowerMenu,
}

/// What pressing the power button asks, which depends on whether holding it
/// down does something else
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerPress {
    /// Act now, if there is anything to do
    Now(Option<Act>),
    /// Do `long` if the button is still down after [`LONG_PRESS`], and
    /// `short` if it is released before
    Wait { short: Option<Act>, long: Request },
}

/// What the keys and the lid do, and what happens to a user who stays away,
/// as the settings say
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Policy {
    power_button: PowerButton,
    power_long_press: LongPress,
    lid_close: LidClose,
    lid_close_on_ac: LidClose,
    /// None for never, as for the other delays
    blank_after: Option<Duration>,
    lock_after: Option<Duration>,
    suspend_after: Option<Duration>,
    suspend_after_on_ac: Option<Duration>,
    /// Whether the screen dims before it blanks
    dim: bool,
    /// What it dims to, in percent of the maximum
    dim_brightness: u32,
}

impl Policy {
    /// Reads the settings. A value that is not valid gives the schema's
    /// default, so this fails only when the schema is not the one expected.
    fn read(engine: &SettingsEngine) -> Result<Policy, String> {
        fn nick<T>(
            engine: &SettingsEngine,
            key: &str,
            parse: fn(&str) -> Option<T>,
        ) -> Result<T, String> {
            match engine.get(key) {
                Ok(Value::String(nick)) => {
                    parse(&nick).ok_or_else(|| format!("{key}: unknown value {nick}"))
                }
                Ok(_) => Err(format!("{key}: not a string")),
                Err(error) => Err(format!("{key}: {error}")),
            }
        }
        fn number(engine: &SettingsEngine, key: &str) -> Result<u32, String> {
            match engine.get(key) {
                Ok(Value::Uint32(number)) => Ok(number),
                Ok(_) => Err(format!("{key}: not an unsigned number")),
                Err(error) => Err(format!("{key}: {error}")),
            }
        }
        fn delay(engine: &SettingsEngine, key: &str) -> Result<Option<Duration>, String> {
            let seconds = number(engine, key)?;
            Ok((seconds > 0).then(|| Duration::from_secs(seconds.into())))
        }
        Ok(Policy {
            dim: match engine.get("idle-dim") {
                Ok(Value::Bool(dim)) => dim,
                Ok(_) => return Err("idle-dim: not a boolean".into()),
                Err(error) => return Err(format!("idle-dim: {error}")),
            },
            dim_brightness: number(engine, "idle-dim-brightness")?,
            blank_after: delay(engine, "idle-blank-delay")?,
            lock_after: delay(engine, "idle-lock-delay")?,
            suspend_after: delay(engine, "idle-suspend-delay")?,
            suspend_after_on_ac: delay(engine, "idle-suspend-delay-on-ac")?,
            power_button: nick(engine, "power-button-action", PowerButton::parse)?,
            power_long_press: nick(engine, "power-button-long-press-action", LongPress::parse)?,
            lid_close: nick(engine, "lid-close-action", LidClose::parse)?,
            lid_close_on_ac: nick(engine, "lid-close-action-on-ac", LidClose::parse)?,
        })
    }

    /// How long the user stays away before each stage. Without `lock`, as
    /// for the greeter, the screen is never locked.
    pub(crate) fn stages(&self, lock: bool) -> Vec<(Stage, Duration)> {
        let lock_after = self.lock_after.filter(|_| lock);
        // The session is idle once something happens to the screen
        let hint = [self.blank_after, lock_after]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(IDLE_HINT_DELAY);
        // Looked at again when due, as the power source may have changed
        let suspend = [self.suspend_after, self.suspend_after_on_ac]
            .into_iter()
            .flatten()
            .min();
        let dim_after = self
            .blank_after
            .filter(|_| self.dim)
            .map(|blank| blank - DIM_BEFORE_BLANK.min(blank / 2));
        [
            (Stage::Hint, Some(hint)),
            (Stage::Lock, lock_after),
            (Stage::Dim, dim_after),
            (Stage::Blank, self.blank_after),
            (Stage::Suspend, suspend),
        ]
        .into_iter()
        .filter_map(|(stage, after)| Some((stage, after?)))
        .collect()
    }

    /// What a dimmed screen is dimmed to, in percent of the maximum
    pub(crate) fn dim_brightness(&self) -> u32 {
        self.dim_brightness
    }

    /// Whether to suspend a user who has been away for `idle_for`, or else how
    /// long to wait before asking again. A lock that keeps the system from
    /// sleeping is respected, even one that would not stop the user.
    pub(crate) fn idle_suspend(
        &self,
        on_ac: bool,
        idle_for: Duration,
        sleep_blocked: bool,
    ) -> Result<(), Duration> {
        let after = if on_ac {
            self.suspend_after_on_ac
        } else {
            self.suspend_after
        };
        match after {
            Some(after) if idle_for < after => Err((after - idle_for).min(SUSPEND_RETRY)),
            Some(_) if !sleep_blocked => Ok(()),
            _ => Err(SUSPEND_RETRY),
        }
    }

    /// What a key does. Suspend and hibernate keys do what they say.
    pub(crate) fn key(&self, key: PowerKey) -> Option<Act> {
        let logind = |action| Some(Act::Logind(Request::Power(action)));
        match key {
            PowerKey::Suspend => logind(Action::Suspend),
            PowerKey::Hibernate => logind(Action::Hibernate),
            PowerKey::Power => match self.power_button {
                PowerButton::Interactive => Some(Act::PowerMenu),
                PowerButton::Suspend => logind(Action::Suspend),
                PowerButton::Hibernate => logind(Action::Hibernate),
                PowerButton::PowerOff => logind(Action::PowerOff),
                PowerButton::Nothing => None,
            },
        }
    }

    /// What pressing the power button does. Like logind, it waits to see how
    /// long the button is held only when holding it does something else.
    pub(crate) fn power_pressed(&self) -> PowerPress {
        let short = self.key(PowerKey::Power);
        match self.power_long_press.request() {
            Some(long) if short != Some(Act::Logind(long)) => PowerPress::Wait { short, long },
            _ => PowerPress::Now(short),
        }
    }

    /// What a closed lid asks of logind: nothing when another screen is in
    /// use, which only turns the built-in one off, or when the lid was
    /// already closed at startup.
    pub(crate) fn lid_closed(
        &self,
        docked: bool,
        at_startup: bool,
        on_ac: bool,
    ) -> Option<Request> {
        if docked || at_startup {
            return None;
        }
        match if on_ac {
            self.lid_close_on_ac
        } else {
            self.lid_close
        } {
            LidClose::Suspend => Some(Request::Power(Action::Suspend)),
            LidClose::Hibernate => Some(Request::Power(Action::Hibernate)),
            LidClose::Lock => Some(Request::LockSession),
            LidClose::Nothing => None,
        }
    }
}

/// Whether the mains power the system, from the power supplies in `root`: one
/// of the mains or USB type that is online.
pub(crate) fn on_ac(root: &Path) -> bool {
    let Ok(supplies) = fs::read_dir(root) else {
        return false;
    };
    supplies.flatten().any(|supply| {
        let read = |name: &str| fs::read_to_string(supply.path().join(name)).unwrap_or_default();
        let kind = read("type");
        let kind = kind.trim();
        (kind == "Mains" || kind.starts_with("USB")) && read("online").trim() == "1"
    })
}

/// The settings, which tell when they change for as long as they are held
pub(crate) struct Settings {
    engine: Arc<SettingsEngine>,
    _watch: Watch,
}

impl Settings {
    /// Opens the settings, and reads them. Changes come through the channel,
    /// for [`Settings::read`] to read again.
    pub(crate) fn load() -> Result<(Settings, Policy, Channel<()>), String> {
        let engine = SettingsEngine::new(SCHEMA, None).map_err(|error| error.to_string())?;
        Self::with_engine(engine)
    }

    fn with_engine(engine: SettingsEngine) -> Result<(Settings, Policy, Channel<()>), String> {
        let (sender, changes) = channel::channel();
        // May be called from any thread, and must not block
        let sender = Mutex::new(sender);
        let watch = engine
            .watch(Arc::new(move |_key: &str| {
                let _ = sender.lock().unwrap().send(());
            }))
            .map_err(|error| error.to_string())?;
        let policy = Policy::read(&engine)?;
        Ok((
            Settings {
                engine: Arc::new(engine),
                _watch: watch,
            },
            policy,
            changes,
        ))
    }

    pub(crate) fn read(&self) -> Result<Policy, String> {
        Policy::read(&self.engine)
    }
}

#[cfg(test)]
mod tests {
    use std::{os::unix::fs::symlink, time::Duration};

    use settei::{backends::MemoryBackend, schema::CompiledSchemas};
    use smithay::reexports::calloop::EventLoop;

    use super::*;

    const SUSPEND: Option<Request> = Some(Request::Power(Action::Suspend));
    const HIBERNATE: Option<Request> = Some(Request::Power(Action::Hibernate));
    const SUSPENDS: Option<Act> = Some(Act::Logind(Request::Power(Action::Suspend)));
    const HIBERNATES: Option<Act> = Some(Act::Logind(Request::Power(Action::Hibernate)));

    fn engine() -> (SettingsEngine, Arc<MemoryBackend>) {
        // The schema as installed
        let schemas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
        let schemas = CompiledSchemas::compile_dir(schemas, true).unwrap();
        let backend = Arc::new(MemoryBackend::default());
        let engine = SettingsEngine::with_backend(&schemas, SCHEMA, None, backend.clone()).unwrap();
        (engine, backend)
    }

    /// What the schema's defaults ask for
    fn defaults() -> Policy {
        Policy::read(&engine().0).unwrap()
    }

    fn set(engine: &SettingsEngine, key: &str, nick: &str) {
        engine.set(key, &Value::String(nick.into())).unwrap();
    }

    #[test]
    fn the_schema_has_the_defaults() {
        assert_eq!(
            defaults(),
            Policy {
                power_button: PowerButton::Interactive,
                power_long_press: LongPress::Nothing,
                lid_close: LidClose::Suspend,
                lid_close_on_ac: LidClose::Suspend,
                blank_after: seconds(300),
                lock_after: seconds(300),
                suspend_after: seconds(900),
                suspend_after_on_ac: None,
                dim: true,
                dim_brightness: 30,
            }
        );
    }

    fn seconds(seconds: u64) -> Option<Duration> {
        Some(Duration::from_secs(seconds))
    }

    fn delays(blank: u32, lock: u32, battery: u32, ac: u32) -> Policy {
        let (engine, _) = engine();
        for (key, value) in [
            ("idle-blank-delay", blank),
            ("idle-lock-delay", lock),
            ("idle-suspend-delay", battery),
            ("idle-suspend-delay-on-ac", ac),
        ] {
            engine.set(key, &Value::Uint32(value)).unwrap();
        }
        engine.set("idle-dim", &Value::Bool(false)).unwrap();
        Policy::read(&engine).unwrap()
    }

    #[test]
    fn the_screen_dims_shortly_before_it_blanks() {
        let dimmed = |dim, blank: u32| {
            let (engine, _) = engine();
            engine.set("idle-dim", &Value::Bool(dim)).unwrap();
            engine
                .set("idle-blank-delay", &Value::Uint32(blank))
                .unwrap();
            let stages = Policy::read(&engine).unwrap().stages(true);
            stages
                .into_iter()
                .find(|(stage, _)| *stage == Stage::Dim)
                .map(|(_, after)| after.as_secs())
        };
        assert_eq!(dimmed(true, 300), Some(270));
        // Halfway when blanking comes soon
        assert_eq!(dimmed(true, 40), Some(20));
        // Not without blanking, or when turned off
        assert_eq!(dimmed(true, 0), None);
        assert_eq!(dimmed(false, 300), None);
    }

    #[test]
    fn the_delays_say_what_happens_when() {
        let at = |seconds| Duration::from_secs(seconds);
        assert_eq!(
            delays(600, 120, 900, 1800).stages(true),
            [
                (Stage::Hint, at(120)),
                (Stage::Lock, at(120)),
                (Stage::Blank, at(600)),
                (Stage::Suspend, at(900)),
            ]
        );
        // The greeter does not lock
        assert_eq!(
            delays(600, 120, 0, 0).stages(false),
            [(Stage::Hint, at(600)), (Stage::Blank, at(600))]
        );
        // With nothing to do, the session still becomes idle
        assert_eq!(
            delays(0, 0, 0, 0).stages(true),
            [(Stage::Hint, IDLE_HINT_DELAY)]
        );
        assert_eq!(
            delays(0, 0, 0, 60).stages(true).last(),
            Some(&(Stage::Suspend, at(60)))
        );
    }

    #[test]
    fn suspending_when_idle_follows_the_power_source_and_the_locks() {
        let policy = delays(0, 0, 100, 1000);
        let at = |seconds| Duration::from_secs(seconds);
        assert_eq!(policy.idle_suspend(false, at(100), false), Ok(()));
        assert_eq!(
            policy.idle_suspend(false, at(100), true),
            Err(SUSPEND_RETRY)
        );
        assert_eq!(
            policy.idle_suspend(true, at(100), false),
            Err(SUSPEND_RETRY)
        );
        assert_eq!(policy.idle_suspend(true, at(990), false), Err(at(10)));
        assert_eq!(policy.idle_suspend(true, at(1000), false), Ok(()));
        // Never on this source, which may change
        let policy = delays(0, 0, 100, 0);
        assert_eq!(
            policy.idle_suspend(true, at(5000), false),
            Err(SUSPEND_RETRY)
        );
    }

    #[test]
    fn another_schema_gives_no_policy() {
        let schemas = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/settings");
        let schemas = CompiledSchemas::compile_dir(schemas, true).unwrap();
        let engine = SettingsEngine::with_backend(
            &schemas,
            "io.liri.fluo.keybindings",
            None,
            Arc::new(MemoryBackend::default()),
        )
        .unwrap();
        assert!(Policy::read(&engine).is_err());
    }

    #[test]
    fn settings_become_the_policy() {
        let (engine, _backend) = engine();
        set(&engine, "power-button-action", "power-off");
        set(&engine, "power-button-long-press-action", "hibernate");
        set(&engine, "lid-close-action", "hibernate");
        set(&engine, "lid-close-action-on-ac", "lock");
        assert_eq!(
            Policy::read(&engine).unwrap(),
            Policy {
                power_button: PowerButton::PowerOff,
                power_long_press: LongPress::Hibernate,
                lid_close: LidClose::Hibernate,
                lid_close_on_ac: LidClose::Lock,
                ..defaults()
            }
        );
    }

    #[test]
    fn every_choice_of_the_schema_is_known() {
        let (engine, _backend) = engine();
        let choices = |key: &str| engine.key(key).unwrap().choices.clone().unwrap();
        for nick in choices("power-button-action") {
            assert!(PowerButton::parse(&nick).is_some(), "{nick}");
        }
        for nick in choices("power-button-long-press-action") {
            assert!(LongPress::parse(&nick).is_some(), "{nick}");
        }
        for nick in choices("lid-close-action") {
            assert!(LidClose::parse(&nick).is_some(), "{nick}");
        }
        assert_eq!(
            choices("lid-close-action"),
            choices("lid-close-action-on-ac")
        );
    }

    #[test]
    fn suspend_and_hibernate_keys_ignore_the_power_button_setting() {
        for power_button in [PowerButton::PowerOff, PowerButton::Nothing] {
            let policy = Policy {
                power_button,
                ..defaults()
            };
            assert_eq!(policy.key(PowerKey::Suspend), SUSPENDS);
            assert_eq!(policy.key(PowerKey::Hibernate), HIBERNATES);
        }
    }

    #[test]
    fn the_power_button_follows_its_setting() {
        let key = |power_button| {
            Policy {
                power_button,
                ..defaults()
            }
            .key(PowerKey::Power)
        };
        assert_eq!(key(PowerButton::Suspend), SUSPENDS);
        assert_eq!(key(PowerButton::Hibernate), HIBERNATES);
        assert_eq!(
            key(PowerButton::PowerOff),
            Some(Act::Logind(Request::Power(Action::PowerOff)))
        );
        assert_eq!(key(PowerButton::Nothing), None);
        assert_eq!(key(PowerButton::Interactive), Some(Act::PowerMenu));
    }

    #[test]
    fn the_power_button_acts_at_once_unless_holding_it_does_something_else() {
        let with = |power_button, power_long_press| Policy {
            power_button,
            power_long_press,
            ..defaults()
        };
        // The default
        assert_eq!(
            defaults().power_pressed(),
            PowerPress::Now(Some(Act::PowerMenu))
        );
        assert_eq!(
            with(PowerButton::Suspend, LongPress::PowerOff).power_pressed(),
            PowerPress::Wait {
                short: SUSPENDS,
                long: Request::Power(Action::PowerOff),
            }
        );
        // A button that does nothing can still do something held down
        assert_eq!(
            with(PowerButton::Nothing, LongPress::Hibernate).power_pressed(),
            PowerPress::Wait {
                short: None,
                long: Request::Power(Action::Hibernate),
            }
        );
        // The same thing either way is no reason to wait
        assert_eq!(
            with(PowerButton::Hibernate, LongPress::Hibernate).power_pressed(),
            PowerPress::Now(HIBERNATES)
        );
        // The menu is not what a long press does
        assert_eq!(
            with(PowerButton::Interactive, LongPress::Suspend).power_pressed(),
            PowerPress::Wait {
                short: Some(Act::PowerMenu),
                long: Request::Power(Action::Suspend),
            }
        );
        assert_eq!(
            with(PowerButton::PowerOff, LongPress::Nothing).power_pressed(),
            PowerPress::Now(Some(Act::Logind(Request::Power(Action::PowerOff))))
        );
    }

    #[test]
    fn the_lid_follows_its_setting_on_battery_and_on_the_mains() {
        let policy = Policy {
            lid_close: LidClose::Hibernate,
            lid_close_on_ac: LidClose::Lock,
            ..defaults()
        };
        assert_eq!(policy.lid_closed(false, false, false), HIBERNATE);
        assert_eq!(
            policy.lid_closed(false, false, true),
            Some(Request::LockSession)
        );
        let nothing = Policy {
            lid_close: LidClose::Nothing,
            lid_close_on_ac: LidClose::Suspend,
            ..policy
        };
        assert_eq!(nothing.lid_closed(false, false, false), None);
        assert_eq!(nothing.lid_closed(false, false, true), SUSPEND);
    }

    #[test]
    fn a_docked_or_already_closed_lid_asks_nothing() {
        let policy = defaults();
        assert_eq!(policy.lid_closed(false, false, false), SUSPEND);
        for on_ac in [false, true] {
            assert_eq!(policy.lid_closed(true, false, on_ac), None);
            assert_eq!(policy.lid_closed(false, true, on_ac), None);
            assert_eq!(policy.lid_closed(true, true, on_ac), None);
        }
    }

    fn supply(root: &Path, name: &str, kind: &str, online: Option<&str>) {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("type"), format!("{kind}\n")).unwrap();
        if let Some(online) = online {
            fs::write(dir.join("online"), format!("{online}\n")).unwrap();
        }
    }

    #[test]
    fn the_mains_online_mean_ac() {
        let dir = tempfile::tempdir().unwrap();
        // A battery has no online file, and is no reason either way
        supply(dir.path(), "BAT0", "Battery", None);
        assert!(!on_ac(dir.path()));
        supply(dir.path(), "AC", "Mains", Some("0"));
        assert!(!on_ac(dir.path()));
        fs::write(dir.path().join("AC/online"), "1\n").unwrap();
        assert!(on_ac(dir.path()));
    }

    #[test]
    fn usb_power_is_ac_too() {
        let dir = tempfile::tempdir().unwrap();
        supply(dir.path(), "BAT0", "Battery", Some("1"));
        assert!(!on_ac(dir.path()));
        supply(dir.path(), "ucsi-source-psy-USBC000:001", "USB", Some("1"));
        assert!(on_ac(dir.path()));
    }

    #[test]
    fn symlinks_and_missing_directories_are_fine() {
        let dir = tempfile::tempdir().unwrap();
        // /sys/class/power_supply holds symbolic links
        let real = dir.path().join("devices");
        fs::create_dir(&real).unwrap();
        supply(&real, "AC", "Mains", Some("1"));
        let class = dir.path().join("class");
        fs::create_dir(&class).unwrap();
        symlink(real.join("AC"), class.join("AC")).unwrap();
        assert!(on_ac(&class));
        assert!(!on_ac(&dir.path().join("missing")));
    }

    #[test]
    fn changes_are_reported_and_read_again() {
        let (engine, _backend) = engine();
        let (settings, policy, changes) = Settings::with_engine(engine).unwrap();
        assert_eq!(policy, defaults());

        let mut event_loop = EventLoop::<bool>::try_new().unwrap();
        event_loop
            .handle()
            .insert_source(changes, |event, _, changed| {
                *changed |= matches!(event, channel::Event::Msg(()));
            })
            .unwrap();
        set(&settings.engine, "lid-close-action", "nothing");
        let mut changed = false;
        event_loop
            .dispatch(Duration::from_millis(100), &mut changed)
            .unwrap();
        assert!(changed);
        assert_eq!(settings.read().unwrap().lid_close, LidClose::Nothing);
    }
}
