// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    thread,
};

use async_channel::{Receiver, Sender};
use futures_util::{StreamExt, stream};
use zbus::{
    Connection, DBusError, MatchRule, MessageStream, fdo,
    names::InterfaceName,
    proxy::MethodFlags,
    zvariant::{DynamicType, OwnedValue},
};

use crate::{
    hash::hash_password,
    props::{ExpirationPolicy, UserProps},
    proxies::{AccountsProxy, MANAGER_PATH, SERVICE, USER_INTERFACE},
};

/// A request that the daemon refused or that failed
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The user it was about, or none for the manager
    pub path: Option<String>,
    /// The name of the method, such as `SetRealName`
    pub method: String,
    /// The D-Bus name of the error, such as `org.freedesktop.Accounts.Error.PermissionDenied`
    pub name: String,
    pub message: String,
}

/// How a user was reached
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Find,
    Create,
}

/// What happened. A user is always reported, by [`Event::User`], before it is
/// listed, found or the current one.
// A user is the large one, and events are sent once
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Whether the daemon answers
    Available(bool),
    Daemon {
        version: String,
        has_no_users: bool,
        has_multiple_users: bool,
    },
    /// Languages of all users, most used first
    UsersLanguages(Vec<String>),
    /// The properties of a user, the first time and when they changed
    User {
        path: String,
        props: UserProps,
    },
    /// The user is one of the cached accounts
    Listed(String),
    /// The user is not one of the cached accounts any more
    Unlisted(String),
    /// The user is gone, and was not the current one
    Forgotten(String),
    /// The account that runs this process
    Current(String),
    Found {
        path: String,
        how: Found,
    },
    Policy {
        path: String,
        policy: ExpirationPolicy,
    },
    /// The daemon took the password of the user. It announces no property
    /// change for one.
    PasswordSet(String),
    Failed(Failure),
}

/// What the manager is asked
#[derive(Clone, Debug)]
pub enum Request {
    /// Ask the daemon again, for example after the system policy changed
    Refresh,
    LoadUsersLanguages,
    FindUserById(i64),
    FindUserByName(String),
    CreateUser {
        user_name: String,
        real_name: String,
        account_type: i32,
    },
    DeleteUser {
        user_id: i64,
        remove_files: bool,
    },
    /// Adds an account to the cached ones
    CacheUser(String),
    UncacheUser(String),
}

/// What a user is asked. The name of the method comes first.
#[derive(Clone, Debug)]
pub enum UserCall {
    Text(&'static str, String),
    Texts(&'static str, Vec<String>),
    Flag(&'static str, bool),
    Number(&'static str, i32),
    /// The password is hashed here, so the daemon never receives it in clear
    Password {
        password: String,
        hint: String,
    },
    /// Minimum and maximum days between changes, days to warn, and days after
    /// the expiration until the account locks. A negative number removes a limit.
    PasswordPolicy([i64; 4]),
    /// Seconds since the epoch, or -1 for never
    AccountExpiration(i64),
    /// Not read automatically, because it requires authorization
    LoadPolicy,
}

enum Command {
    Request(Request),
    User(String, UserCall),
}

enum Purpose {
    Find,
    Create,
    Cache,
}

/// What a spawned call found out for the loop
enum Internal {
    Path(Purpose, String),
}

type Sink = dyn Fn(Event) -> bool + Send + Sync;

/// Follows AccountsService until it is dropped
pub struct Service {
    commands: Sender<Command>,
}

impl Service {
    /// Starts following the daemon on the system bus. `sink` gets every event,
    /// from another thread, and returns whether it still wants them.
    pub fn start(sink: impl Fn(Event) -> bool + Send + Sync + 'static) -> Service {
        Service::spawn(None, Arc::new(sink))
    }

    /// Starts following the daemon on a bus of the caller's
    pub fn start_on(
        connection: Connection,
        sink: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Service {
        Service::spawn(Some(connection), Arc::new(sink))
    }

    fn spawn(connection: Option<Connection>, sink: Arc<Sink>) -> Service {
        let (commands, receiver) = async_channel::unbounded();
        let spawned = thread::Builder::new()
            .name("fluo-accounts".into())
            .spawn(move || {
                zbus::block_on(async {
                    let connection = match connection {
                        Some(connection) => connection,
                        None => match Connection::system().await {
                            Ok(connection) => connection,
                            Err(error) => {
                                eprintln!("fluo-accounts: cannot reach the system bus: {error}");
                                return;
                            }
                        },
                    };
                    if let Err(error) = run(connection, receiver, sink).await {
                        eprintln!("fluo-accounts: {error}");
                    }
                })
            });
        if let Err(error) = spawned {
            eprintln!("fluo-accounts: cannot start a thread: {error}");
        }
        Service { commands }
    }

    /// Asks the manager. Failures are reported as [`Event::Failed`]. Returns
    /// false when the service is not running, in which case there will be no event.
    pub fn request(&self, request: Request) -> bool {
        self.commands.try_send(Command::Request(request)).is_ok()
    }

    /// Asks a user, by its object path, as [`Service::request`] does
    pub fn user(&self, path: &str, call: UserCall) -> bool {
        self.commands
            .try_send(Command::User(path.to_owned(), call))
            .is_ok()
    }
}

enum Input {
    Command(Command),
    Closed,
    Owner(fdo::NameOwnerChanged),
    UserAdded(String),
    UserDeleted(String),
    ManagerProperties,
    UserChanged(String),
    Internal(Internal),
}

struct Worker {
    connection: Connection,
    manager: AccountsProxy<'static>,
    properties: fdo::PropertiesProxy<'static>,
    sink: Arc<Sink>,
    internal: Sender<Internal>,
    /// The users that were read, as they are
    users: HashMap<String, UserProps>,
    /// The cached accounts
    listed: HashSet<String>,
    current: Option<String>,
    available: bool,
    daemon: Option<(String, bool, bool)>,
    listening: bool,
}

async fn run(
    connection: Connection,
    commands: Receiver<Command>,
    sink: Arc<Sink>,
) -> zbus::Result<()> {
    let manager = AccountsProxy::new(&connection).await?;
    let properties = fdo::PropertiesProxy::builder(&connection)
        .destination(SERVICE)?
        .path(MANAGER_PATH)?
        .build()
        .await?;
    let owners = fdo::DBusProxy::new(&connection)
        .await?
        .receive_name_owner_changed()
        .await?;
    let added = manager.receive_user_added().await?;
    let deleted = manager.receive_user_deleted().await?;
    let property_changes = properties.receive_properties_changed().await?;
    let user_changes = MessageStream::for_match_rule(
        MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(USER_INTERFACE)?
            .member("Changed")?
            .build(),
        &connection,
        None,
    )
    .await?;
    let (internal, internal_events) = async_channel::unbounded();

    let mut inputs = stream::select_all([
        commands
            .map(Input::Command)
            .chain(stream::once(async { Input::Closed }))
            .boxed_local(),
        owners.map(Input::Owner).boxed_local(),
        added
            .filter_map(|signal| async move {
                signal
                    .args()
                    .ok()
                    .map(|args| Input::UserAdded(args.user.to_string()))
            })
            .boxed_local(),
        deleted
            .filter_map(|signal| async move {
                signal
                    .args()
                    .ok()
                    .map(|args| Input::UserDeleted(args.user.to_string()))
            })
            .boxed_local(),
        property_changes
            .filter_map(|signal| async move {
                let args = signal.args().ok()?;
                (args.interface_name().as_str() == SERVICE).then_some(Input::ManagerProperties)
            })
            .boxed_local(),
        user_changes
            .filter_map(|message| async move {
                let message = message.ok()?;
                let path = message.header().path()?.to_string();
                Some(Input::UserChanged(path))
            })
            .boxed_local(),
        internal_events.map(Input::Internal).boxed_local(),
    ]);

    let mut worker = Worker {
        connection,
        manager,
        properties,
        sink,
        internal,
        users: HashMap::new(),
        listed: HashSet::new(),
        current: None,
        available: false,
        daemon: None,
        listening: true,
    };
    worker.load().await;

    while let Some(input) = inputs.next().await {
        match input {
            Input::Closed => break,
            Input::Command(command) => worker.command(command).await,
            Input::Owner(signal) => {
                if let Ok(args) = signal.args()
                    && args.name().as_str() == SERVICE
                {
                    // Reload when the daemon is restarted, forget it when it goes away
                    if args.new_owner().is_none() {
                        worker.set_available(false);
                    } else {
                        worker.load().await;
                    }
                }
            }
            Input::UserAdded(path) => worker.list(&path).await,
            Input::UserDeleted(path) => worker.deleted(&path),
            Input::ManagerProperties => worker.refresh_daemon().await,
            Input::UserChanged(path) => {
                if worker.users.contains_key(&path) {
                    worker.load_user(&path).await;
                }
            }
            Input::Internal(Internal::Path(purpose, path)) => worker.reached(purpose, path).await,
        }
        if !worker.listening {
            break;
        }
    }
    Ok(())
}

impl Worker {
    fn emit(&mut self, event: Event) {
        if self.listening {
            self.listening = (self.sink)(event);
        }
    }

    fn set_available(&mut self, available: bool) {
        if std::mem::replace(&mut self.available, available) != available {
            self.emit(Event::Available(available));
        }
    }

    fn fail(&mut self, path: Option<&str>, method: &str, error: &zbus::Error) {
        let (name, message) = describe(error);
        self.emit(Event::Failed(Failure {
            path: path.map(str::to_owned),
            method: method.to_owned(),
            name,
            message,
        }));
    }

    /// Reads everything again, when the daemon appears or comes back
    async fn load(&mut self) {
        self.refresh_daemon().await;

        let known: Vec<String> = self.users.keys().cloned().collect();
        for path in known {
            self.load_user(&path).await;
        }

        match self.manager.list_cached_users().await {
            Ok(paths) => {
                let cached: HashSet<String> = paths.iter().map(|path| path.to_string()).collect();
                // Accounts removed while the daemon was away
                let gone: Vec<String> = self.listed.difference(&cached).cloned().collect();
                for path in gone {
                    self.deleted(&path);
                }
                for path in paths {
                    self.list(path.as_str()).await;
                }
            }
            Err(error) => self.fail(None, "ListCachedUsers", &error),
        }

        let uid = i64::from(rustix::process::getuid().as_raw());
        match self.manager.find_user_by_id(uid).await {
            Ok(path) => self.reached_current(path.to_string()).await,
            Err(error) => self.fail(None, "FindUserById", &error),
        }
    }

    async fn refresh_daemon(&mut self) {
        let interface = InterfaceName::from_static_str_unchecked(SERVICE);
        let answer = self
            .properties
            .get_all(interface)
            .await
            .map_err(zbus::Error::from);
        let properties: HashMap<String, OwnedValue> = match answer {
            Ok(properties) => properties,
            Err(error) => {
                self.set_available(false);
                self.fail(None, "GetAll", &error);
                return;
            }
        };
        let text = |name: &str| match properties.get(name).map(|value| &**value) {
            Some(zbus::zvariant::Value::Str(text)) => text.to_string(),
            _ => String::new(),
        };
        let flag = |name: &str| {
            matches!(
                properties.get(name).map(|value| &**value),
                Some(zbus::zvariant::Value::Bool(true))
            )
        };
        let daemon = (
            text("DaemonVersion"),
            flag("HasNoUsers"),
            flag("HasMultipleUsers"),
        );
        if self.daemon.as_ref() != Some(&daemon) {
            self.daemon = Some(daemon.clone());
            self.emit(Event::Daemon {
                version: daemon.0,
                has_no_users: daemon.1,
                has_multiple_users: daemon.2,
            });
        }
        self.set_available(true);
    }

    /// Reads a user, and reports it if it is new or changed
    async fn load_user(&mut self, path: &str) -> bool {
        let interface = InterfaceName::from_static_str_unchecked(USER_INTERFACE);
        let properties = match user_properties(&self.connection, path, interface).await {
            Ok(properties) => properties,
            Err(error) => {
                self.fail(Some(path), "GetAll", &error);
                return false;
            }
        };
        let props = UserProps::from_dbus(&properties);
        if self.users.get(path) != Some(&props) {
            self.users.insert(path.to_owned(), props.clone());
            self.emit(Event::User {
                path: path.to_owned(),
                props,
            });
        }
        true
    }

    /// Makes a user one of the cached accounts, once it is known
    async fn list(&mut self, path: &str) {
        self.listed.insert(path.to_owned());
        if (self.users.contains_key(path) || self.load_user(path).await)
            && self.listed.contains(path)
        {
            self.emit(Event::Listed(path.to_owned()));
        }
    }

    fn deleted(&mut self, path: &str) {
        self.listed.remove(path);
        if !self.users.contains_key(path) {
            return;
        }
        self.emit(Event::Unlisted(path.to_owned()));
        // UncacheUser also announces it, and the current user still exists then
        if self.current.as_deref() != Some(path) {
            self.users.remove(path);
            self.emit(Event::Forgotten(path.to_owned()));
        }
    }

    async fn reached_current(&mut self, path: String) {
        if self.load_user(&path).await {
            self.current = Some(path.clone());
            self.emit(Event::Current(path));
        }
    }

    /// A spawned call found a user path
    async fn reached(&mut self, purpose: Purpose, path: String) {
        if !self.load_user(&path).await {
            return;
        }
        match purpose {
            Purpose::Find => self.emit(Event::Found {
                path,
                how: Found::Find,
            }),
            Purpose::Create => self.emit(Event::Found {
                path,
                how: Found::Create,
            }),
            Purpose::Cache => self.list(&path).await,
        }
    }

    async fn command(&mut self, command: Command) {
        match command {
            Command::Request(Request::Refresh) => self.load().await,
            Command::Request(request) => self.request(request),
            Command::User(path, call) => self.user_call(path, call),
        }
    }

    /// Runs a call that may wait for the user to authenticate, without
    /// holding up the rest
    fn spawn(&self, call: impl Future<Output = ()> + Send + 'static) {
        self.connection
            .executor()
            .spawn(call, "fluo-accounts call")
            .detach();
    }

    fn request(&mut self, request: Request) {
        let manager = self.manager.clone();
        let sink = self.sink.clone();
        let internal = self.internal.clone();
        let failed = move |method: &str, error: &zbus::Error| {
            let (name, message) = describe(error);
            sink(Event::Failed(Failure {
                path: None,
                method: method.to_owned(),
                name,
                message,
            }));
        };
        let sink = self.sink.clone();
        match request {
            Request::Refresh => {}
            Request::LoadUsersLanguages => self.spawn(async move {
                match manager.get_users_languages().await {
                    Ok(languages) => {
                        sink(Event::UsersLanguages(languages));
                    }
                    Err(error) => failed("GetUsersLanguages", &error),
                }
            }),
            Request::FindUserById(id) => self.spawn(async move {
                match manager.find_user_by_id(id).await {
                    Ok(path) => {
                        let _ = internal
                            .send(Internal::Path(Purpose::Find, path.to_string()))
                            .await;
                    }
                    Err(error) => failed("FindUserById", &error),
                }
            }),
            Request::FindUserByName(name) => self.spawn(async move {
                match manager.find_user_by_name(&name).await {
                    Ok(path) => {
                        let _ = internal
                            .send(Internal::Path(Purpose::Find, path.to_string()))
                            .await;
                    }
                    Err(error) => failed("FindUserByName", &error),
                }
            }),
            Request::CreateUser {
                user_name,
                real_name,
                account_type,
            } => self.spawn(async move {
                match manager
                    .create_user(&user_name, &real_name, account_type)
                    .await
                {
                    Ok(path) => {
                        let _ = internal
                            .send(Internal::Path(Purpose::Create, path.to_string()))
                            .await;
                    }
                    Err(error) => failed("CreateUser", &error),
                }
            }),
            Request::DeleteUser {
                user_id,
                remove_files,
            } => self.spawn(async move {
                if let Err(error) = manager.delete_user(user_id, remove_files).await {
                    failed("DeleteUser", &error);
                }
            }),
            Request::CacheUser(name) => self.spawn(async move {
                match manager.cache_user(&name).await {
                    Ok(path) => {
                        let _ = internal
                            .send(Internal::Path(Purpose::Cache, path.to_string()))
                            .await;
                    }
                    Err(error) => failed("CacheUser", &error),
                }
            }),
            // The daemon announces UserDeleted
            Request::UncacheUser(name) => self.spawn(async move {
                if let Err(error) = manager.uncache_user(&name).await {
                    failed("UncacheUser", &error);
                }
            }),
        }
    }

    fn user_call(&mut self, path: String, call: UserCall) {
        let connection = self.connection.clone();
        let sink = self.sink.clone();
        self.spawn(async move {
            let (method, result) = perform(&connection, &path, &call, &sink).await;
            match result {
                Ok(()) if method == "SetPassword" => {
                    sink(Event::PasswordSet(path));
                }
                Ok(()) => {}
                Err((name, message)) => {
                    sink(Event::Failed(Failure {
                        path: Some(path),
                        method: method.to_owned(),
                        name,
                        message,
                    }));
                }
            }
        });
    }
}

async fn user_properties(
    connection: &Connection,
    path: &str,
    interface: InterfaceName<'_>,
) -> zbus::Result<HashMap<String, OwnedValue>> {
    fdo::PropertiesProxy::builder(connection)
        .destination(SERVICE)?
        .path(path.to_owned())?
        .build()
        .await?
        .get_all(interface)
        .await
        .map_err(zbus::Error::from)
}

/// The D-Bus name and the message of an error
type Failed = (String, String);

/// Calls a method of a user, which may wait for the user to authenticate
async fn call<B>(connection: &Connection, path: &str, method: &str, body: &B) -> Result<(), Failed>
where
    B: serde::Serialize + DynamicType,
{
    async {
        zbus::Proxy::new(connection, SERVICE, path.to_owned(), USER_INTERFACE)
            .await?
            .call_with_flags::<_, _, ()>(method, MethodFlags::AllowInteractiveAuth.into(), body)
            .await?;
        Ok(())
    }
    .await
    .map_err(|error: zbus::Error| describe(&error))
}

/// Does what a user is asked, and returns the name of the method
async fn perform(
    connection: &Connection,
    path: &str,
    request: &UserCall,
    sink: &Arc<Sink>,
) -> (&'static str, Result<(), Failed>) {
    match request {
        UserCall::Text(method, value) => (method, call(connection, path, method, &(value,)).await),
        UserCall::Texts(method, value) => (method, call(connection, path, method, &(value,)).await),
        UserCall::Flag(method, value) => (method, call(connection, path, method, &(value,)).await),
        UserCall::Number(method, value) => {
            (method, call(connection, path, method, &(value,)).await)
        }
        UserCall::Password { password, hint } => {
            let Some(hashed) = hash_password(password) else {
                return (
                    "SetPassword",
                    Err((
                        "org.freedesktop.Accounts.Error.Failed".into(),
                        "Could not hash the password".into(),
                    )),
                );
            };
            (
                "SetPassword",
                call(connection, path, "SetPassword", &(hashed, hint)).await,
            )
        }
        UserCall::PasswordPolicy([min, max, warn, lock]) => (
            "SetPasswordExpirationPolicy",
            call(
                connection,
                path,
                "SetPasswordExpirationPolicy",
                &(*min, *max, *warn, *lock),
            )
            .await,
        ),
        UserCall::AccountExpiration(seconds) => (
            "SetUserExpirationPolicy",
            call(connection, path, "SetUserExpirationPolicy", &(*seconds,)).await,
        ),
        UserCall::LoadPolicy => {
            let method = "GetPasswordExpirationPolicy";
            let answer = async {
                zbus::Proxy::new(connection, SERVICE, path.to_owned(), USER_INTERFACE)
                    .await?
                    .call_with_flags::<_, _, (i64, i64, i64, i64, i64, i64)>(
                        method,
                        MethodFlags::AllowInteractiveAuth.into(),
                        &(),
                    )
                    .await
            }
            .await;
            match answer {
                Ok(answer) => {
                    if let Some(answer) = answer {
                        sink(Event::Policy {
                            path: path.to_owned(),
                            policy: ExpirationPolicy::from_answer(answer),
                        });
                    }
                    (method, Ok(()))
                }
                Err(error) => (method, Err(describe(&error))),
            }
        }
    }
}

/// The D-Bus name and the message of an error
fn describe(error: &zbus::Error) -> (String, String) {
    match error {
        zbus::Error::MethodError(name, description, _) => {
            (name.to_string(), description.clone().unwrap_or_default())
        }
        zbus::Error::FDO(error) => (
            error.name().to_string(),
            error.description().unwrap_or_default().to_owned(),
        ),
        other => (
            "org.freedesktop.DBus.Error.Failed".to_owned(),
            other.to_string(),
        ),
    }
}
