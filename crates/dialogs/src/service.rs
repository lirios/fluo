// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's side: the D-Bus object, and the thread that keeps it on the bus.

use std::{
    env,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    thread,
};

use async_channel::{Receiver, Sender};
use enumflags2::BitFlags;
use futures_util::{StreamExt, stream};
use zbus::{Connection, connection, fdo, interface, message::Header, names::BusName};

use crate::{
    AccessRequest, Answer, AppChoice, AppChooserRequest, ENDED, LauncherAnswer, LauncherRequest,
    NAME, PATH, PORTAL_NAME,
    queue::{Caller, Queue, Verdict},
    runs,
};

/// What the user interface has to do
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The service takes requests
    Serving,
    /// Show this, and answer with [`Service::grant`] or [`Service::deny`].
    /// Only one request, of either kind, is shown at a time.
    Access { ticket: u32, request: AccessRequest },
    /// Show this, and answer with [`Service::choose`] or [`Service::deny`]
    AppChooser {
        ticket: u32,
        request: AppChooserRequest,
    },
    /// Show this, and answer with [`Service::choose`] or [`Service::deny`]
    Launcher {
        ticket: u32,
        request: LauncherRequest,
    },
    /// Offer these applications in what `ticket` shows
    Choices { ticket: u32, choices: Vec<String> },
    /// Take down what `ticket` shows: it needs no answer any more
    Closed { ticket: u32 },
}

type Shared = Arc<Mutex<Queue>>;

/// The portal's executable: `$FLUO_PORTAL_PATH`, or where the build said it
/// would be installed
fn portal_program() -> Option<PathBuf> {
    env::var_os("FLUO_PORTAL_PATH")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| option_env!("FLUO_PORTAL_PATH").map(PathBuf::from))
}

/// Who the service takes calls from
enum Check {
    /// The other end of a peer-to-peer connection
    Peer,
    /// The owner of the portal's name, when it runs this program
    Portal(Option<PathBuf>),
}

fn lock(queue: &Shared) -> MutexGuard<'_, Queue> {
    queue.lock().unwrap_or_else(|error| error.into_inner())
}

/// Serves the dialogs until it is dropped, which fails the pending calls
pub struct Service {
    queue: Shared,
    _stop: Sender<()>,
}

impl Service {
    /// Serves on the session bus, for the portal's program: the one named by
    /// `$FLUO_PORTAL_PATH`, or the one the build installs. Without either,
    /// every call is refused. It connects from another thread, and says
    /// [`Event::Serving`] once it is there.
    ///
    /// `sink` gets every event, from any thread. It must not call back into
    /// the service.
    pub fn start(sink: impl Fn(Event) + Send + 'static) -> Service {
        let (service, queue, stopped) = Service::new(sink);
        let program = portal_program();
        if program.is_none() {
            eprintln!("fluo-dialogs: the portal's path is not known; set FLUO_PORTAL_PATH");
        }
        spawn(move || {
            zbus::block_on(async {
                let serve =
                    async { serve_bus(connection::Builder::session()?, program, &queue).await };
                match serve.await {
                    Ok((connection, changes)) => run(connection, changes, queue, stopped).await,
                    Err(error) => eprintln!("fluo-dialogs: cannot serve: {error}"),
                }
            })
        });
        service
    }

    /// Serves on a bus of the caller's, for the portal that runs `program`, and
    /// returns once it does
    pub fn start_on(
        bus: connection::Builder<'_>,
        program: impl Into<PathBuf>,
        sink: impl Fn(Event) + Send + 'static,
    ) -> zbus::Result<Service> {
        let (service, queue, stopped) = Service::new(sink);
        let program = Some(program.into());
        let (connection, changes) = zbus::block_on(serve_bus(bus, program, &queue))?;
        spawn(move || zbus::block_on(run(connection, changes, queue, stopped)));
        Ok(service)
    }

    /// Serves the other end of a peer-to-peer connection, and returns once
    /// that is made. There is no bus to ask who the other end is, so it is
    /// taken to be the portal. A bus connection is refused.
    pub fn serve_peer(
        peer: connection::Builder<'_>,
        sink: impl Fn(Event) + Send + 'static,
    ) -> zbus::Result<Service> {
        let (service, queue, stopped) = Service::new(sink);
        let connection = zbus::block_on(export(peer, &queue, Check::Peer)?.build())?;
        if connection.unique_name().is_some() {
            return Err(zbus::Error::Failure(
                "only a peer-to-peer connection can be served unchecked".into(),
            ));
        }
        lock(&queue).emit(Event::Serving);
        spawn(move || zbus::block_on(run(connection, stream::pending(), queue, stopped)));
        Ok(service)
    }

    fn new(sink: impl Fn(Event) + Send + 'static) -> (Service, Shared, Receiver<()>) {
        let queue = Arc::new(Mutex::new(Queue::new(Box::new(sink))));
        let (stop, stopped) = async_channel::bounded(1);
        let service = Service {
            queue: Arc::clone(&queue),
            _stop: stop,
        };
        (service, queue, stopped)
    }

    /// The user allows the request `ticket`, with a value for each of its
    /// choices, in their order
    pub fn grant(&self, ticket: u32, selected: &[String]) {
        lock(&self.queue).answer(ticket, Verdict::Allow(selected));
    }

    /// The user picks `value` for the request `ticket`: the application to
    /// use, or the name of a launcher
    pub fn choose(&self, ticket: u32, value: &str) {
        lock(&self.queue).answer(ticket, Verdict::Choose(value));
    }

    /// The user refuses the request `ticket`
    pub fn deny(&self, ticket: u32) {
        lock(&self.queue).answer(ticket, Verdict::Refuse);
    }
}

fn spawn(body: impl FnOnce() + Send + 'static) {
    let spawned = thread::Builder::new()
        .name("fluo-dialogs".into())
        .spawn(body);
    if let Err(error) = spawned {
        eprintln!("fluo-dialogs: cannot start a thread: {error}");
    }
}

/// Adds the object to a connection that is being made. It is there before the
/// first message is read, so that no call gets lost.
fn export<'a>(
    builder: connection::Builder<'a>,
    queue: &Shared,
    check: Check,
) -> zbus::Result<connection::Builder<'a>> {
    let dialogs = Dialogs {
        queue: Arc::clone(queue),
        check,
    };
    builder.serve_at(PATH, dialogs)
}

/// Connects, exports the object and asks for the name. Also returns the
/// changes of the portal's name.
async fn serve_bus(
    bus: connection::Builder<'_>,
    program: Option<PathBuf>,
    queue: &Shared,
) -> zbus::Result<(Connection, fdo::NameOwnerChangedStream)> {
    let connection = export(bus, queue, Check::Portal(program))?.build().await?;
    let changes = fdo::DBusProxy::new(&connection)
        .await?
        .receive_name_owner_changed_with_args(&[(0, PORTAL_NAME)])
        .await?;
    // Without flags, so that nobody can take the name from a running shell, and
    // a request for an owned name is queued: a shell that is being replaced, as
    // on a reload, keeps it until it is gone. zbus's default flags allow and
    // ask for replacement.
    connection
        .request_name_with_flags(NAME, BitFlags::empty())
        .await?;
    lock(queue).emit(Event::Serving);
    Ok((connection, changes))
}

async fn run(
    connection: Connection,
    mut changes: impl stream::Stream<Item = fdo::NameOwnerChanged> + Unpin,
    queue: Shared,
    stopped: Receiver<()>,
) {
    let follow = async {
        while let Some(signal) = changes.next().await {
            if let Ok(args) = signal.args()
                && let Some(old) = args.old_owner().as_ref()
            {
                lock(&queue).drop_caller(old.as_str());
            }
        }
        // Nothing left to follow, but the service goes on
        std::future::pending::<()>().await
    };
    let stop = async {
        // Only ever closed
        let _ = stopped.recv().await;
    };
    futures_util::pin_mut!(follow, stop);
    futures_util::future::select(follow, stop).await;
    // The bus fails the calls that are still pending
    if let Err(error) = connection.close().await {
        eprintln!("fluo-dialogs: could not leave the bus: {error}");
    }
}

struct Dialogs {
    queue: Shared,
    check: Check,
}

impl Dialogs {
    /// Who calls, if it may
    async fn caller(
        &self,
        connection: &Connection,
        header: &Header<'_>,
        id: u32,
    ) -> fdo::Result<Caller> {
        let name = header.sender().map(|name| name.to_string());
        if let Check::Portal(program) = &self.check {
            let denied = || fdo::Error::AccessDenied("Only the portal may ask for dialogs".into());
            let dbus = fdo::DBusProxy::new(connection).await?;
            let portal = BusName::try_from(PORTAL_NAME).map_err(zbus::Error::from)?;
            let owner = dbus.get_name_owner(portal).await.ok();
            let sender = header.sender().ok_or_else(denied)?;
            if owner.as_ref().is_none_or(|owner| **owner != *sender) {
                return Err(denied());
            }
            // Anybody can take the name, so look at what its owner runs
            let pid = dbus
                .get_connection_unix_process_id(BusName::Unique(sender.as_ref()))
                .await?;
            if !program.as_deref().is_some_and(|program| runs(pid, program)) {
                eprintln!("fluo-dialogs: refused process {pid}: it is not the portal's program");
                return Err(denied());
            }
        }
        Ok(Caller { name, id })
    }
}

#[interface(name = "io.liri.Fluo.Dialogs")]
impl Dialogs {
    #[zbus(out_args("response", "choices"))]
    async fn access_dialog(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        id: u32,
        request: AccessRequest,
    ) -> fdo::Result<Answer> {
        let caller = self.caller(connection, &header, id).await?;
        let answer = lock(&self.queue).push(caller, request);
        Ok(answer.recv().await.unwrap_or((ENDED, Vec::new())))
    }

    #[zbus(out_args("response", "choice"))]
    async fn choose_application(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        id: u32,
        request: AppChooserRequest,
    ) -> fdo::Result<AppChoice> {
        let caller = self.caller(connection, &header, id).await?;
        let answer = lock(&self.queue).push(caller, request);
        let (response, mut values) = answer.recv().await.unwrap_or((ENDED, Vec::new()));
        let choice = values.pop().map(|(_, app_id)| app_id).unwrap_or_default();
        Ok((response, choice))
    }

    #[zbus(out_args("response", "name"))]
    async fn install_launcher(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        id: u32,
        request: LauncherRequest,
    ) -> fdo::Result<LauncherAnswer> {
        let caller = self.caller(connection, &header, id).await?;
        let answer = lock(&self.queue).push(caller, request);
        let (response, mut values) = answer.recv().await.unwrap_or((ENDED, Vec::new()));
        let name = values.pop().map(|(_, name)| name).unwrap_or_default();
        Ok((response, name))
    }

    async fn update_choices(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        id: u32,
        choices: Vec<String>,
    ) -> fdo::Result<()> {
        let caller = self.caller(connection, &header, id).await?;
        lock(&self.queue).update(&caller, choices);
        Ok(())
    }

    async fn close(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        id: u32,
    ) -> fdo::Result<()> {
        let caller = self.caller(connection, &header, id).await?;
        lock(&self.queue).close(&caller);
        Ok(())
    }
}
