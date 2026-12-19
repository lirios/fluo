// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What Fluo's programs need from systemd-logind: its manager, login
//! sessions and seats, inhibitor locks and what they hold back, the power
//! actions, writing backlight brightness, and locking the screen before the
//! system sleeps.
//!
//! The proxies are also generated as blocking `*ProxyBlocking` types, for
//! callers without an async runtime, such as the compositor, which also
//! controls its login session through [`controller`].

mod blocked;
pub mod brightness;
pub mod controller;
mod lock;
mod login;
pub mod power;
pub mod sleep;

use std::{
    fmt,
    ops::{BitOr, BitOrAssign},
    os::fd::{AsFd, BorrowedFd},
    sync::Arc,
};

pub use blocked::{Blocker, blocked, sleep_blockers, watch_blocked};
pub use lock::{Request, ScreenLock};
pub use login::{Login, idle_time, system_manager};
use rustix::io::{FdFlags, fcntl_setfd};
use zbus::{
    proxy,
    zvariant::{Fd, OwnedFd, OwnedObjectPath},
};

/// An inhibitor lock as logind lists it: what, who, why, mode, user ID and
/// process ID
pub type InhibitorEntry = (String, String, String, String, u32, u32);

/// The login session of the caller, as logind resolves it
pub const AUTO_SESSION: &str = "/org/freedesktop/login1/session/auto";

#[proxy(
    interface = "org.freedesktop.login1.Manager",
    default_service = "org.freedesktop.login1",
    default_path = "/org/freedesktop/login1"
)]
pub trait Manager {
    fn get_session(&self, id: &str) -> zbus::Result<OwnedObjectPath>;
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, pid: u32) -> zbus::Result<OwnedObjectPath>;
    /// Prefer [`inhibit`], which keeps the lock from leaking into children
    fn inhibit(&self, what: &str, who: &str, why: &str, mode: &str) -> zbus::Result<OwnedFd>;
    /// Whether the caller may power off, as `yes`, `challenge` (after
    /// authenticating), `no` or `na`: see [`power::Capability`]
    fn can_power_off(&self) -> zbus::Result<String>;
    fn can_reboot(&self) -> zbus::Result<String>;
    fn can_suspend(&self) -> zbus::Result<String>;
    fn can_hibernate(&self) -> zbus::Result<String>;
    fn can_hybrid_sleep(&self) -> zbus::Result<String>;
    /// The power actions take whether polkit may ask the user to authenticate.
    /// Prefer [`power::perform`], which also lets logind know that the caller
    /// is ready to wait for it.
    fn power_off(&self, interactive: bool) -> zbus::Result<()>;
    fn reboot(&self, interactive: bool) -> zbus::Result<()>;
    fn suspend(&self, interactive: bool) -> zbus::Result<()>;
    fn hibernate(&self, interactive: bool) -> zbus::Result<()>;
    fn hybrid_sleep(&self, interactive: bool) -> zbus::Result<()>;
    #[zbus(signal)]
    fn prepare_for_shutdown(&self, start: bool) -> zbus::Result<()>;
    /// Sent with `true` before the system sleeps, and `false` once it woke up
    #[zbus(signal)]
    fn prepare_for_sleep(&self, start: bool) -> zbus::Result<()>;
    /// Every lock, as what, who, why, mode, user ID and process ID: see
    /// [`sleep_blockers`]
    fn list_inhibitors(&self) -> zbus::Result<Vec<InhibitorEntry>>;
    /// What the `block` locks hold back, as a colon-separated list
    // Never cached, nor is the next one: see [`watch_blocked`]
    #[zbus(property(emits_changed_signal = "false"))]
    fn block_inhibited(&self) -> zbus::Result<String>;
    /// The same for `block-weak` locks, since systemd 257
    #[zbus(property(emits_changed_signal = "false"))]
    fn block_weak_inhibited(&self) -> zbus::Result<String>;
}

#[proxy(
    interface = "org.freedesktop.login1.Session",
    default_service = "org.freedesktop.login1"
)]
pub trait Session {
    fn lock(&self) -> zbus::Result<()>;
    fn set_idle_hint(&self, idle: bool) -> zbus::Result<()>;
    /// Tells logind and its clients that the screen is locked
    fn set_locked_hint(&self, locked: bool) -> zbus::Result<()>;
    /// Sent when something, such as `loginctl lock-session`, asks the session
    /// to lock its screen
    #[zbus(signal, name = "Lock")]
    fn lock_requested(&self) -> zbus::Result<()>;
    /// Sent when something asks the session to unlock, which logind checks
    /// with polkit
    #[zbus(signal, name = "Unlock")]
    fn unlock_requested(&self) -> zbus::Result<()>;
    /// Sets the session type, such as `wayland`; only for its controller
    fn set_type(&self, type_: &str) -> zbus::Result<()>;
    /// Makes the caller the session controller, which opens its devices
    fn take_control(&self, force: bool) -> zbus::Result<()>;
    fn release_control(&self) -> zbus::Result<()>;
    /// Opens a device of the seat, and tells whether it starts paused
    fn take_device(&self, major: u32, minor: u32) -> zbus::Result<(OwnedFd, bool)>;
    fn release_device(&self, major: u32, minor: u32) -> zbus::Result<()>;
    /// Answers a `PauseDevice` of type `pause`
    #[zbus(no_reply)]
    fn pause_device_complete(&self, major: u32, minor: u32) -> zbus::Result<()>;
    /// Writes a backlight or LED brightness without special permissions
    #[zbus(no_reply)]
    fn set_brightness(&self, subsystem: &str, name: &str, brightness: u32) -> zbus::Result<()>;
    /// The controller lost a device: `pause` waits for `PauseDeviceComplete`,
    /// `force` does not, and `gone` means the device was removed
    #[zbus(signal)]
    fn pause_device(&self, major: u32, minor: u32, type_: &str) -> zbus::Result<()>;
    /// A paused device is back, through a new descriptor
    #[zbus(signal)]
    fn resume_device(&self, major: u32, minor: u32, fd: Fd<'_>) -> zbus::Result<()>;
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;
    /// Whether the session is in the foreground of its seat
    #[zbus(property)]
    fn active(&self) -> zbus::Result<bool>;
    /// The id and object path of the session's seat, empty without one
    #[zbus(property)]
    fn seat(&self) -> zbus::Result<(String, OwnedObjectPath)>;
    #[zbus(property, name = "VTNr")]
    fn vtnr(&self) -> zbus::Result<u32>;
    #[zbus(property)]
    fn locked_hint(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn idle_hint(&self) -> zbus::Result<bool>;
    #[zbus(property)]
    fn idle_since_hint_monotonic(&self) -> zbus::Result<u64>;
}

#[proxy(
    interface = "org.freedesktop.login1.Seat",
    default_service = "org.freedesktop.login1"
)]
pub trait Seat {
    /// Switches to a virtual terminal; only for a session controller
    fn switch_to(&self, vtnr: u32) -> zbus::Result<()>;
    #[zbus(property)]
    fn id(&self) -> zbus::Result<String>;
    /// Whether the seat has virtual terminals
    #[zbus(property, name = "CanTTY")]
    fn can_tty(&self) -> zbus::Result<bool>;
}

/// A login session found in logind
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSession {
    pub path: OwnedObjectPath,
    /// Not named by an id, so children may need to be told which it is
    pub by_pid: bool,
}

/// Finds a login session by its id, such as `$XDG_SESSION_ID`, or else the
/// one of this process
pub async fn find_session(
    manager: &ManagerProxy<'_>,
    id: Option<&str>,
) -> zbus::Result<FoundSession> {
    Ok(match id {
        Some(id) => FoundSession {
            path: manager.get_session(id).await?,
            by_pid: false,
        },
        None => FoundSession {
            path: manager.get_session_by_pid(std::process::id()).await?,
            by_pid: true,
        },
    })
}

/// Twins of the async helpers, for callers without an async runtime
pub mod blocking {
    use super::{FoundSession, ManagerProxyBlocking};

    /// Finds a login session as [`find_session`](super::find_session) does
    pub fn find_session(
        manager: &ManagerProxyBlocking<'_>,
        id: Option<&str>,
    ) -> zbus::Result<FoundSession> {
        Ok(match id {
            Some(id) => FoundSession {
                path: manager.get_session(id)?,
                by_pid: false,
            },
            None => FoundSession {
                path: manager.get_session_by_pid(std::process::id())?,
                by_pid: true,
            },
        })
    }
}

/// What an inhibitor lock holds back; combine them with `|`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct What(u8);

impl What {
    pub const SHUTDOWN: What = What(1 << 0);
    pub const SLEEP: What = What(1 << 1);
    pub const IDLE: What = What(1 << 2);
    pub const HANDLE_POWER_KEY: What = What(1 << 3);
    pub const HANDLE_SUSPEND_KEY: What = What(1 << 4);
    pub const HANDLE_HIBERNATE_KEY: What = What(1 << 5);
    pub const HANDLE_LID_SWITCH: What = What(1 << 6);

    const NAMES: [(What, &'static str); 7] = [
        (What::SHUTDOWN, "shutdown"),
        (What::SLEEP, "sleep"),
        (What::IDLE, "idle"),
        (What::HANDLE_POWER_KEY, "handle-power-key"),
        (What::HANDLE_SUSPEND_KEY, "handle-suspend-key"),
        (What::HANDLE_HIBERNATE_KEY, "handle-hibernate-key"),
        (What::HANDLE_LID_SWITCH, "handle-lid-switch"),
    ];

    pub const fn empty() -> What {
        What(0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: What) -> bool {
        self.0 & other.0 == other.0
    }

    /// Reads logind's colon-separated list, leaving out what is not known
    pub fn parse(list: &str) -> What {
        list.split(':').fold(What::empty(), |what, name| {
            What::NAMES
                .iter()
                .find(|(_, known)| *known == name)
                .map_or(what, |(found, _)| what | *found)
        })
    }
}

impl BitOr for What {
    type Output = What;

    fn bitor(self, other: What) -> What {
        What(self.0 | other.0)
    }
}

impl BitOrAssign for What {
    fn bitor_assign(&mut self, other: What) {
        self.0 |= other.0;
    }
}

/// The colon-separated list logind takes
impl fmt::Display for What {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names = What::NAMES
            .iter()
            .filter(|(what, _)| self.contains(*what))
            .map(|(_, name)| *name);
        if let Some(first) = names.next() {
            f.write_str(first)?;
        }
        for name in names {
            write!(f, ":{name}")?;
        }
        Ok(())
    }
}

/// Whether logind waits for the lock to go, or only for a while
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Block,
    /// Like `block`, but not held against the user who took the lock, nor
    /// against root. Since systemd 257: see [`inhibit_weakly`].
    BlockWeak,
    Delay,
}

impl Mode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Mode::Block => "block",
            Mode::BlockWeak => "block-weak",
            Mode::Delay => "delay",
        }
    }
}

/// An inhibitor lock, released when dropped
#[derive(Debug)]
pub struct Inhibitor(OwnedFd);

impl AsFd for Inhibitor {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Takes an inhibitor lock that child processes do not inherit
pub async fn inhibit(
    manager: &ManagerProxy<'_>,
    what: What,
    who: &str,
    why: &str,
    mode: Mode,
) -> zbus::Result<Inhibitor> {
    if what.is_empty() {
        return Err(zbus::Error::Failure("there is nothing to inhibit".into()));
    }
    let fd = manager
        .inhibit(&what.to_string(), who, why, mode.as_str())
        .await?;
    // A child holding the descriptor would keep the lock after its owner lets
    // it go; zbus does not promise close-on-exec
    fcntl_setfd(&fd, FdFlags::CLOEXEC)
        .map_err(|error| zbus::Error::InputOutput(Arc::new(error.into())))?;
    Ok(Inhibitor(fd))
}

/// Takes a lock that does not stand in the way of its own user, in
/// [`Mode::BlockWeak`]. Before systemd 257, which does not know that mode, a
/// `block` lock already behaves like this.
pub async fn inhibit_weakly(
    manager: &ManagerProxy<'_>,
    what: What,
    who: &str,
    why: &str,
) -> zbus::Result<Inhibitor> {
    match inhibit(manager, what, who, why, Mode::BlockWeak).await {
        Err(zbus::Error::MethodError(name, ..))
            if name.as_str() == "org.freedesktop.DBus.Error.InvalidArgs" =>
        {
            inhibit(manager, what, who, why, Mode::Block).await
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_joins_names_in_logind_order() {
        assert_eq!(What::empty().to_string(), "");
        assert_eq!(What::IDLE.to_string(), "idle");
        assert_eq!((What::IDLE | What::SLEEP).to_string(), "sleep:idle");
        let mut keys = What::HANDLE_LID_SWITCH;
        keys |= What::HANDLE_POWER_KEY | What::HANDLE_SUSPEND_KEY;
        keys |= What::HANDLE_HIBERNATE_KEY;
        assert_eq!(
            keys.to_string(),
            "handle-power-key:handle-suspend-key:handle-hibernate-key:handle-lid-switch"
        );
        assert_eq!(What::SHUTDOWN.to_string(), "shutdown");
    }

    #[test]
    fn what_reads_logind_lists() {
        assert_eq!(What::parse(""), What::empty());
        assert_eq!(What::parse("idle"), What::IDLE);
        assert_eq!(What::parse("sleep:later:idle"), What::SLEEP | What::IDLE);
    }

    #[test]
    fn what_contains_its_parts() {
        let what = What::SLEEP | What::IDLE;
        assert!(what.contains(What::SLEEP));
        assert!(what.contains(What::IDLE));
        assert!(!what.contains(What::SHUTDOWN));
        assert!(!what.is_empty());
        assert!(What::default().is_empty());
    }

    #[test]
    fn modes_have_logind_names() {
        assert_eq!(Mode::Block.as_str(), "block");
        assert_eq!(Mode::BlockWeak.as_str(), "block-weak");
        assert_eq!(Mode::Delay.as_str(), "delay");
    }
}
