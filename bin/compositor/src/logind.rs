// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The compositor as the handler of the power keys and the lid switch, and
//! what it asks of logind then.
//!
//! logind acts on those events itself, unless something holds an inhibitor
//! for them. The [`Handler`] holds them for as long as it lives, which is as
//! long as the compositor does: if the compositor crashes, logind takes the
//! events back. Only a backend that reads the input devices of its own seat
//! may have one, because the inhibitors would take the keys away from a host
//! desktop.
//!
//! Power actions are D-Bus calls that can take a while, so a thread of their
//! own makes them, and the event loop hears the [`Outcome`] on a channel.

use std::{sync::mpsc, thread};

use fluo_logind::{
    Inhibitor, ManagerProxy, Mode, SessionProxy, What, inhibit,
    power::{self, Action},
};
use smithay::reexports::calloop::channel::{self, Channel};
use zbus::{Connection, zvariant::OwnedObjectPath};

/// Why the compositor holds back the power, suspend and hibernate keys
const KEYS_WHO: &str = "Fluo/Keys";
const KEYS_WHY: &str = "Fluo handles the power, suspend and hibernate keys";
/// Why the compositor holds back the lid switch
const LID_WHO: &str = "Fluo/Lid";
const LID_WHY: &str = "Fluo handles the lid switch";

/// Something to ask of logind
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Request {
    Power(Action),
    /// Asks the session to lock its screen, as `loginctl lock-session` does:
    /// the shell does it
    LockSession,
}

impl Request {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Request::Power(action) => action.name(),
            Request::LockSession => "Lock",
        }
    }
}

/// What logind answered to a request
#[derive(Debug)]
pub(crate) struct Outcome {
    pub(crate) request: Request,
    pub(crate) result: zbus::Result<()>,
}

/// Holds logind's inhibitors for the power keys and the lid switch, and does
/// the power actions they lead to. Dropping it gives them back to logind.
pub(crate) struct Handler {
    requests: mpsc::Sender<Request>,
    _keys: Inhibitor,
    _lid: Inhibitor,
}

impl Handler {
    /// Takes both inhibitors, or neither, on the system bus connection of the
    /// login session, whose object path is `session`. The outcomes of the
    /// requests come through the channel.
    pub(crate) fn start(
        connection: &Connection,
        session: &OwnedObjectPath,
    ) -> zbus::Result<(Handler, Channel<Outcome>)> {
        let manager = zbus::block_on(ManagerProxy::new(connection))?;
        let session = zbus::block_on(
            SessionProxy::builder(connection)
                .path(session.clone())?
                .build(),
        )?;
        let (keys, lid) = zbus::block_on(async {
            let keys = inhibit(
                &manager,
                What::HANDLE_POWER_KEY | What::HANDLE_SUSPEND_KEY | What::HANDLE_HIBERNATE_KEY,
                KEYS_WHO,
                KEYS_WHY,
                Mode::Block,
            )
            .await?;
            let lid = inhibit(
                &manager,
                What::HANDLE_LID_SWITCH,
                LID_WHO,
                LID_WHY,
                Mode::Block,
            )
            .await?;
            Ok::<_, zbus::Error>((keys, lid))
        })?;

        let (requests, queue) = mpsc::channel::<Request>();
        let (sender, outcomes) = channel::channel();
        thread::Builder::new()
            .name("fluo-power".into())
            .spawn(move || {
                // Ends with the handler, which owns the other side
                for request in queue {
                    let result = zbus::block_on(async {
                        match request {
                            // Interactive would let polkit ask a user who is not there
                            Request::Power(action) => power::perform(&manager, action, false).await,
                            Request::LockSession => session.lock().await,
                        }
                    });
                    // The event loop is gone once nothing receives
                    if sender.send(Outcome { request, result }).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| zbus::Error::InputOutput(error.into()))?;
        Ok((
            Handler {
                requests,
                _keys: keys,
                _lid: lid,
            },
            outcomes,
        ))
    }

    /// Asks logind for something, without waiting for it
    pub(crate) fn perform(&self, request: Request) {
        if self.requests.send(request).is_err() {
            eprintln!(
                "Could not ask logind to {}: its thread ended",
                request.name()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        os::{fd::OwnedFd, unix::net::UnixStream},
        sync::{Arc, Mutex},
        thread,
        time::{Duration, Instant},
    };

    use zbus::{connection, interface, zvariant};

    use super::*;

    /// What the mock logind was asked, and the write ends of the pipes behind
    /// its inhibitors, which fail to write once the reader let go
    #[derive(Default)]
    struct Record {
        calls: Vec<String>,
        pipes: Vec<std::fs::File>,
    }

    struct Manager {
        record: Arc<Mutex<Record>>,
        /// An error for the call to this method
        fail: Option<&'static str>,
    }

    struct Session(Manager);

    impl Manager {
        fn call(&self, call: &str) -> zbus::fdo::Result<()> {
            self.record.lock().unwrap().calls.push(call.to_owned());
            match self.fail {
                Some(method) if call.starts_with(method) => {
                    Err(zbus::fdo::Error::AccessDenied("no".into()))
                }
                _ => Ok(()),
            }
        }
    }

    #[interface(name = "org.freedesktop.login1.Manager")]
    impl Manager {
        fn inhibit(
            &self,
            what: String,
            who: String,
            why: String,
            mode: String,
        ) -> zbus::fdo::Result<zvariant::OwnedFd> {
            self.call(&format!("Inhibit {what} {who} {why} {mode}"))?;
            let (reader, writer) = std::io::pipe().unwrap();
            self.record
                .lock()
                .unwrap()
                .pipes
                .push(std::fs::File::from(OwnedFd::from(writer)));
            Ok(OwnedFd::from(reader).into())
        }

        fn suspend(&self, interactive: bool) -> zbus::fdo::Result<()> {
            self.call(&format!("Suspend {interactive}"))
        }

        fn hibernate(&self, interactive: bool) -> zbus::fdo::Result<()> {
            self.call(&format!("Hibernate {interactive}"))
        }

        fn power_off(&self, interactive: bool) -> zbus::fdo::Result<()> {
            self.call(&format!("PowerOff {interactive}"))
        }
    }

    #[interface(name = "org.freedesktop.login1.Session")]
    impl Session {
        fn lock(&self) -> zbus::fdo::Result<()> {
            self.0.call("Lock")
        }
    }

    const SESSION: &str = "/org/freedesktop/login1/session/_31";

    fn session() -> OwnedObjectPath {
        OwnedObjectPath::try_from(SESSION).unwrap()
    }

    /// A mock logind, and a connection to it, without a bus
    fn connect(fail: Option<&'static str>) -> (Connection, Connection, Arc<Mutex<Record>>) {
        let record = Arc::<Mutex<Record>>::default();
        let (server, client) = UnixStream::pair().unwrap();
        let manager = || Manager {
            record: Arc::clone(&record),
            fail,
        };
        let (manager, session) = (manager(), Session(manager()));
        // Each side waits for the other to greet it
        let server = thread::spawn(move || {
            zbus::block_on(
                connection::Builder::async_io_unix_stream(server)
                    .server(zbus::Guid::generate())
                    .unwrap()
                    .p2p()
                    .serve_at("/org/freedesktop/login1", manager)
                    .unwrap()
                    .serve_at(SESSION, session)
                    .unwrap()
                    .build(),
            )
        });
        let client = zbus::block_on(
            connection::Builder::async_io_unix_stream(client)
                .p2p()
                .build(),
        );
        (server.join().unwrap().unwrap(), client.unwrap(), record)
    }

    fn calls(record: &Mutex<Record>) -> Vec<String> {
        record.lock().unwrap().calls.clone()
    }

    /// Whether the handler still holds the read end of the pipe
    fn held(record: &Mutex<Record>, index: usize) -> bool {
        record.lock().unwrap().pipes[index].write_all(b"x").is_ok()
    }

    fn wait_for_outcome(outcomes: Channel<Outcome>) -> Outcome {
        let mut event_loop =
            smithay::reexports::calloop::EventLoop::<Option<Outcome>>::try_new().unwrap();
        event_loop
            .handle()
            .insert_source(outcomes, |event, _, outcome| {
                if let channel::Event::Msg(event) = event {
                    *outcome = Some(event);
                }
            })
            .unwrap();
        let mut outcome = None;
        let start = Instant::now();
        while outcome.is_none() && start.elapsed() < Duration::from_secs(5) {
            event_loop
                .dispatch(Duration::from_millis(50), &mut outcome)
                .unwrap();
        }
        outcome.expect("logind answered")
    }

    #[test]
    fn holds_both_inhibitors_until_dropped() {
        let (_server, client, record) = connect(None);
        let (handler, _outcomes) = Handler::start(&client, &session()).unwrap();
        assert_eq!(
            calls(&record),
            [
                "Inhibit handle-power-key:handle-suspend-key:handle-hibernate-key \
                 Fluo/Keys Fluo handles the power, suspend and hibernate keys block",
                "Inhibit handle-lid-switch Fluo/Lid Fluo handles the lid switch block",
            ]
        );
        assert!(held(&record, 0));
        assert!(held(&record, 1));
        drop(handler);
        assert!(!held(&record, 0));
        assert!(!held(&record, 1));
    }

    #[test]
    fn inhibitors_are_close_on_exec() {
        let (_server, client, _record) = connect(None);
        let (handler, _outcomes) = Handler::start(&client, &session()).unwrap();
        for inhibitor in [&handler._keys, &handler._lid] {
            let flags = rustix::io::fcntl_getfd(inhibitor).unwrap();
            assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
        }
    }

    #[test]
    fn takes_neither_when_the_second_is_refused() {
        let (_server, client, record) = connect(Some("Inhibit handle-lid"));
        assert!(Handler::start(&client, &session()).is_err());
        assert_eq!(calls(&record).len(), 2);
        // The first one, already taken, is let go again
        assert!(!held(&record, 0));
    }

    #[test]
    fn power_actions_reach_logind_without_asking_for_authentication() {
        let (_server, client, record) = connect(None);
        let (handler, outcomes) = Handler::start(&client, &session()).unwrap();
        handler.perform(Request::Power(Action::Suspend));
        let outcome = wait_for_outcome(outcomes);
        assert_eq!(outcome.request, Request::Power(Action::Suspend));
        outcome.result.unwrap();
        assert_eq!(calls(&record).last().unwrap(), "Suspend false");
    }

    #[test]
    fn each_request_calls_its_method() {
        let (_server, client, record) = connect(None);
        let (handler, outcomes) = Handler::start(&client, &session()).unwrap();
        let mut event_loop =
            smithay::reexports::calloop::EventLoop::<Vec<Request>>::try_new().unwrap();
        event_loop
            .handle()
            .insert_source(outcomes, |event, _, done| {
                if let channel::Event::Msg(outcome) = event {
                    done.push(outcome.request);
                }
            })
            .unwrap();
        let requests = [
            Request::Power(Action::Suspend),
            Request::Power(Action::Hibernate),
            Request::Power(Action::PowerOff),
            Request::LockSession,
        ];
        for request in requests {
            handler.perform(request);
        }
        let mut done = Vec::new();
        let start = Instant::now();
        while done.len() < requests.len() && start.elapsed() < Duration::from_secs(5) {
            event_loop
                .dispatch(Duration::from_millis(50), &mut done)
                .unwrap();
        }
        assert_eq!(done, requests);
        assert_eq!(
            calls(&record)[2..],
            ["Suspend false", "Hibernate false", "PowerOff false", "Lock"]
        );
    }

    #[test]
    fn a_refused_request_is_reported() {
        let (_server, client, _record) = connect(Some("Hibernate"));
        let (handler, outcomes) = Handler::start(&client, &session()).unwrap();
        handler.perform(Request::Power(Action::Hibernate));
        let outcome = wait_for_outcome(outcomes);
        assert_eq!(outcome.request, Request::Power(Action::Hibernate));
        assert!(outcome.result.is_err());
    }
}
