// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Controlling a login session, as a compositor on a console does.
//!
//! The session controller opens the devices of its seat through logind, which
//! takes them away while another session is in the foreground. It uses the
//! blocking API, because opening a device cannot wait for an async runtime.
//! Signals arrive on threads of their own, and go to a callback.

use std::{
    collections::HashMap,
    fmt, io,
    os::fd::{AsFd, AsRawFd, OwnedFd, RawFd},
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use rustix::{
    fs::{Dev, major, minor, stat},
    io::{FdFlags, fcntl_setfd},
};
use zbus::{
    MatchRule, Message,
    blocking::{Connection, MessageIterator},
    message,
    zvariant::{Fd, OwnedObjectPath, OwnedValue},
};

use crate::{
    ManagerProxyBlocking, SeatProxyBlocking, SessionProxyBlocking, blocking::find_session,
};

const SERVICE: &str = "org.freedesktop.login1";
const SESSION_INTERFACE: &str = "org.freedesktop.login1.Session";
const MANAGER_INTERFACE: &str = "org.freedesktop.login1.Manager";
const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";

/// How logind takes a device away
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseKind {
    /// logind waits for [`Controller::pause_device_complete`], or a timeout
    Pause,
    /// Already taken away
    Force,
    /// The device was removed
    Gone,
}

impl PauseKind {
    fn parse(kind: &str) -> Option<PauseKind> {
        match kind {
            "pause" => Some(PauseKind::Pause),
            "force" => Some(PauseKind::Force),
            "gone" => Some(PauseKind::Gone),
            _ => None,
        }
    }
}

/// What logind tells the session controller
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    PauseDevice {
        major: u32,
        minor: u32,
        kind: PauseKind,
    },
    /// A paused device is back. Its new descriptor shares its file with the
    /// one taken before, so it is not passed on.
    ResumeDevice { major: u32, minor: u32 },
    /// The session came to the foreground of its seat, or left it
    Active(bool),
    /// `true` before the system sleeps, `false` once it woke up
    PrepareForSleep(bool),
}

/// Why a login session cannot be controlled, or a device opened
#[derive(Debug)]
pub enum Error {
    Bus(zbus::Error),
    Io(io::Error),
    /// The session has no seat with consoles: it is not a graphical login
    NoSeat(String),
}

impl Error {
    /// The errno that best describes the error, for C callers such as libinput
    pub fn raw_os_error(&self) -> i32 {
        use rustix::io::Errno;
        match self {
            Error::Io(error) => error.raw_os_error().unwrap_or(Errno::IO.raw_os_error()),
            Error::Bus(zbus::Error::MethodError(name, ..)) => errno_of_error_name(name.as_str())
                .unwrap_or(Errno::IO)
                .raw_os_error(),
            Error::Bus(_) => Errno::IO.raw_os_error(),
            Error::NoSeat(_) => Errno::NODEV.raw_os_error(),
        }
    }

    /// Whether another program holds the device, such as the GPU's DRM master
    pub fn is_busy(&self) -> bool {
        self.raw_os_error() == rustix::io::Errno::BUSY.raw_os_error()
    }
}

/// The errno behind a D-Bus error name: logind names the errno of what failed
/// `System.Error.EBUSY`, and has its own name for denied access.
fn errno_of_error_name(name: &str) -> Option<rustix::io::Errno> {
    use rustix::io::Errno;
    if name == "org.freedesktop.DBus.Error.AccessDenied" {
        return Some(Errno::PERM);
    }
    Some(match name.strip_prefix("System.Error.")? {
        "EBUSY" => Errno::BUSY,
        "EPERM" => Errno::PERM,
        "EACCES" => Errno::ACCESS,
        "ENODEV" => Errno::NODEV,
        "ENOENT" => Errno::NOENT,
        "EINVAL" => Errno::INVAL,
        "EEXIST" | "EALREADY" => Errno::ALREADY,
        _ => return None,
    })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Bus(error) => error.fmt(f),
            Error::Io(error) => error.fmt(f),
            Error::NoSeat(why) => write!(f, "the login session {why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<zbus::Error> for Error {
    fn from(error: zbus::Error) -> Self {
        Error::Bus(error)
    }
}

impl From<zbus::fdo::Error> for Error {
    fn from(error: zbus::fdo::Error) -> Self {
        Error::Bus(error.into())
    }
}

impl From<rustix::io::Errno> for Error {
    fn from(error: rustix::io::Errno) -> Self {
        Error::Io(error.into())
    }
}

/// The major and minor numbers of a device, as logind takes them
pub fn device_numbers(rdev: Dev) -> (u32, u32) {
    (major(rdev), minor(rdev))
}

struct Inner {
    connection: Connection,
    path: OwnedObjectPath,
    session: SessionProxyBlocking<'static>,
    seat: SeatProxyBlocking<'static>,
    id: String,
    vtnr: u32,
    seat_id: String,
    active: AtomicBool,
    /// The device each open descriptor belongs to
    devices: Mutex<HashMap<RawFd, (u32, u32)>>,
}

/// A login session with the caller as its controller. Clones share it.
#[derive(Clone)]
pub struct Controller(Arc<Inner>);

impl Controller {
    /// Takes control of the login session with this id, such as
    /// `$XDG_SESSION_ID`, or else of the one of this process. It must be on a
    /// seat with consoles.
    pub fn take(connection: &Connection, session_id: Option<&str>) -> Result<Controller, Error> {
        let manager = ManagerProxyBlocking::new(connection)?;
        let found = find_session(&manager, session_id)?;
        let session = SessionProxyBlocking::builder(connection)
            .path(found.path.clone())?
            .build()?;
        let (seat_id, seat_path) = session.seat()?;
        if seat_id.is_empty() {
            return Err(Error::NoSeat("has no seat".into()));
        }
        let seat = SeatProxyBlocking::builder(connection)
            .path(seat_path)?
            .build()?;
        if !seat.can_tty()? {
            return Err(Error::NoSeat(format!(
                "is on {seat_id}, which has no consoles"
            )));
        }
        session.take_control(false)?;
        let active = session.active()?;
        let (id, vtnr) = (session.id()?, session.vtnr()?);
        Ok(Controller(Arc::new(Inner {
            connection: connection.clone(),
            path: found.path,
            session,
            seat,
            id,
            vtnr,
            seat_id,
            active: AtomicBool::new(active),
            devices: Mutex::default(),
        })))
    }

    pub fn connection(&self) -> &Connection {
        &self.0.connection
    }

    /// The object path of the login session
    pub fn path(&self) -> &OwnedObjectPath {
        &self.0.path
    }

    /// The id of the login session, such as `3` or `c1`
    pub fn id(&self) -> &str {
        &self.0.id
    }

    /// The console of the login session, or 0 when it has none
    pub fn vtnr(&self) -> u32 {
        self.0.vtnr
    }

    /// The id of the session's seat, such as `seat0`
    pub fn seat(&self) -> &str {
        &self.0.seat_id
    }

    /// Whether the session is in the foreground, as the last signal told
    pub fn is_active(&self) -> bool {
        self.0.active.load(Ordering::SeqCst)
    }

    /// Sets the session type, such as `wayland`
    pub fn set_type(&self, session_type: &str) -> Result<(), Error> {
        Ok(self.0.session.set_type(session_type)?)
    }

    /// Opens a device of the seat. logind opens it read-write, close-on-exec
    /// and non-blocking, and takes it away while the session is in the
    /// background.
    pub fn open(&self, path: &Path) -> Result<OwnedFd, Error> {
        let numbers = device_numbers(stat(path)?.st_rdev);
        let (fd, _paused) = self.0.session.take_device(numbers.0, numbers.1)?;
        let fd = OwnedFd::from(fd);
        // zbus does not promise close-on-exec, and children must not get it
        fcntl_setfd(&fd, FdFlags::CLOEXEC)?;
        self.0
            .devices
            .lock()
            .unwrap()
            .insert(fd.as_raw_fd(), numbers);
        Ok(fd)
    }

    /// Closes a device opened with [`Controller::open`], and gives it back
    pub fn close(&self, fd: OwnedFd) -> Result<(), Error> {
        let numbers = self
            .0
            .devices
            .lock()
            .unwrap()
            .remove(&fd.as_fd().as_raw_fd());
        drop(fd);
        match numbers {
            Some((major, minor)) => Ok(self.0.session.release_device(major, minor)?),
            None => Ok(()),
        }
    }

    /// Lets logind go on taking a device away
    pub fn pause_device_complete(&self, major: u32, minor: u32) -> Result<(), Error> {
        Ok(self.0.session.pause_device_complete(major, minor)?)
    }

    /// Switches the seat to a virtual terminal, counted from 1
    pub fn switch_to(&self, vt: u32) -> Result<(), Error> {
        Ok(self.0.seat.switch_to(vt)?)
    }

    /// Sends what logind tells the controller to `callback`, from threads
    /// of their own, until the callback returns `false`
    pub fn watch(
        &self,
        callback: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Result<(), Error> {
        let session_rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .sender(SERVICE)?
            .path(self.0.path.clone())?
            .build();
        let sleep_rule = MatchRule::builder()
            .msg_type(message::Type::Signal)
            .sender(SERVICE)?
            .interface(MANAGER_INTERFACE)?
            .member("PrepareForSleep")?
            .build();
        let callback = Arc::new(callback);
        for rule in [session_rule, sleep_rule] {
            let messages = MessageIterator::for_match_rule(rule, &self.0.connection, None)?;
            let inner = self.0.clone();
            let callback = callback.clone();
            thread::Builder::new()
                .name("fluo-logind".into())
                .spawn(move || forward(messages, &inner, &*callback))
                .map_err(Error::Io)?;
        }
        Ok(())
    }
}

fn forward(messages: MessageIterator, inner: &Inner, callback: &dyn Fn(Event) -> bool) {
    for message in messages {
        let message = match message {
            Ok(message) => message,
            Err(error) => {
                eprintln!("Could not read a signal from logind: {error}");
                continue;
            }
        };
        let event = match decode(&message) {
            Decoded::Event(event) => event,
            // Not sent along with the change, so ask for it
            Decoded::ActiveInvalidated => match inner.session.active() {
                Ok(active) => Event::Active(active),
                Err(error) => {
                    eprintln!("Could not read whether the session is active: {error}");
                    continue;
                }
            },
            Decoded::Nothing => continue,
        };
        if let Event::Active(active) = event {
            inner.active.store(active, Ordering::SeqCst);
        }
        if !callback(event) {
            return;
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decoded {
    Event(Event),
    ActiveInvalidated,
    Nothing,
}

fn decode(message: &Message) -> Decoded {
    let header = message.header();
    let (Some(interface), Some(member)) = (header.interface(), header.member()) else {
        return Decoded::Nothing;
    };
    let body = message.body();
    let event = match (interface.as_str(), member.as_str()) {
        (SESSION_INTERFACE, "PauseDevice") => {
            body.deserialize::<(u32, u32, &str)>()
                .ok()
                .and_then(|(major, minor, kind)| {
                    Some(Event::PauseDevice {
                        major,
                        minor,
                        kind: PauseKind::parse(kind)?,
                    })
                })
        }
        (SESSION_INTERFACE, "ResumeDevice") => body
            .deserialize::<(u32, u32, Fd<'_>)>()
            .ok()
            .map(|(major, minor, _fd)| Event::ResumeDevice { major, minor }),
        (MANAGER_INTERFACE, "PrepareForSleep") => {
            body.deserialize::<bool>().ok().map(Event::PrepareForSleep)
        }
        (PROPERTIES_INTERFACE, "PropertiesChanged") => {
            let Ok((changed_interface, changed, invalidated)) =
                body.deserialize::<(&str, HashMap<&str, OwnedValue>, Vec<&str>)>()
            else {
                return Decoded::Nothing;
            };
            if changed_interface != SESSION_INTERFACE {
                return Decoded::Nothing;
            }
            if let Some(active) = changed.get("Active") {
                bool::try_from(active).ok().map(Event::Active)
            } else if invalidated.contains(&"Active") {
                return Decoded::ActiveInvalidated;
            } else {
                None
            }
        }
        _ => None,
    };
    event.map_or(Decoded::Nothing, Decoded::Event)
}

#[cfg(test)]
mod tests {
    use zbus::zvariant::Value;

    use super::*;

    const PATH: &str = "/org/freedesktop/login1/session/_31";

    macro_rules! signal {
        ($interface:expr, $member:expr, $body:expr) => {
            Message::signal(PATH, $interface, $member)
                .unwrap()
                .build($body)
                .unwrap()
        };
    }

    #[test]
    fn pause_kinds_have_logind_names() {
        assert_eq!(PauseKind::parse("pause"), Some(PauseKind::Pause));
        assert_eq!(PauseKind::parse("force"), Some(PauseKind::Force));
        assert_eq!(PauseKind::parse("gone"), Some(PauseKind::Gone));
        assert_eq!(PauseKind::parse("later"), None);
    }

    #[test]
    fn logind_names_errors_after_errnos() {
        use rustix::io::Errno;
        assert_eq!(errno_of_error_name("System.Error.EBUSY"), Some(Errno::BUSY));
        assert_eq!(
            errno_of_error_name("System.Error.ENODEV"),
            Some(Errno::NODEV)
        );
        assert_eq!(
            errno_of_error_name("org.freedesktop.DBus.Error.AccessDenied"),
            Some(Errno::PERM)
        );
        assert_eq!(errno_of_error_name("System.Error.EWHATEVER"), None);
        assert_eq!(errno_of_error_name("org.example.Other"), None);

        let busy = Error::Bus(zbus::Error::MethodError(
            "System.Error.EBUSY".try_into().unwrap(),
            None,
            Message::signal(PATH, "org.example.I", "M")
                .unwrap()
                .build(&())
                .unwrap(),
        ));
        assert!(busy.is_busy());
        assert!(!Error::NoSeat("has no seat".into()).is_busy());
    }

    #[test]
    fn device_numbers_split_dev_t() {
        // /dev/dri/card1 and /dev/input/event3
        assert_eq!(device_numbers(rustix::fs::makedev(226, 1)), (226, 1));
        assert_eq!(device_numbers(rustix::fs::makedev(13, 67)), (13, 67));
    }

    #[test]
    fn decodes_device_signals() {
        let message = signal!(SESSION_INTERFACE, "PauseDevice", &(226u32, 1u32, "pause"));
        assert_eq!(
            decode(&message),
            Decoded::Event(Event::PauseDevice {
                major: 226,
                minor: 1,
                kind: PauseKind::Pause,
            })
        );
        let message = signal!(SESSION_INTERFACE, "PauseDevice", &(13u32, 64u32, "odd"));
        assert_eq!(decode(&message), Decoded::Nothing);

        let (reader, _writer) = std::io::pipe().unwrap();
        let message = signal!(
            SESSION_INTERFACE,
            "ResumeDevice",
            &(226u32, 1u32, Fd::from(&reader))
        );
        assert_eq!(
            decode(&message),
            Decoded::Event(Event::ResumeDevice {
                major: 226,
                minor: 1
            })
        );
    }

    #[test]
    fn decodes_the_session_becoming_active() {
        let changed = HashMap::from([("Active", Value::from(true))]);
        let message = signal!(
            PROPERTIES_INTERFACE,
            "PropertiesChanged",
            &(SESSION_INTERFACE, changed, Vec::<&str>::new())
        );
        assert_eq!(decode(&message), Decoded::Event(Event::Active(true)));

        let message = signal!(
            PROPERTIES_INTERFACE,
            "PropertiesChanged",
            &(
                SESSION_INTERFACE,
                HashMap::<&str, Value>::new(),
                vec!["Active"]
            )
        );
        assert_eq!(decode(&message), Decoded::ActiveInvalidated);

        // Other properties and interfaces mean nothing here
        let changed = HashMap::from([("IdleHint", Value::from(true))]);
        let message = signal!(
            PROPERTIES_INTERFACE,
            "PropertiesChanged",
            &(SESSION_INTERFACE, changed, Vec::<&str>::new())
        );
        assert_eq!(decode(&message), Decoded::Nothing);
        let changed = HashMap::from([("Active", Value::from(false))]);
        let message = signal!(
            PROPERTIES_INTERFACE,
            "PropertiesChanged",
            &("org.example.Other", changed, Vec::<&str>::new())
        );
        assert_eq!(decode(&message), Decoded::Nothing);
    }

    #[test]
    fn decodes_sleep() {
        let message = signal!(MANAGER_INTERFACE, "PrepareForSleep", &true);
        assert_eq!(
            decode(&message),
            Decoded::Event(Event::PrepareForSleep(true))
        );
    }
}
