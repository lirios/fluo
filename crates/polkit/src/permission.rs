// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{collections::HashMap, sync::Arc, thread};

use async_channel::{Receiver, Sender};
use futures_util::{StreamExt, stream};
use zbus::{Connection, DBusError};
use zbus_polkit::policykit1::{
    AuthorityProxy, AuthorizationResult, CheckAuthorizationFlags, Subject,
};

/// What happened
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The program is authorized for the action, or is not any more. It is
    /// reported when that changes, not when it is read again.
    Authorized(bool),
    /// The user is being asked to authenticate, or is done with it
    Asking(bool),
    /// Authorizing did not work, and why, for the user to read. Dismissing the
    /// prompt is not a failure.
    Failed(String),
}

enum Command {
    Action(String),
    Authorize,
}

type Sink = dyn Fn(Event) -> bool + Send + Sync;

/// The authorization of this process for one action, followed until it is dropped
pub struct Permission {
    commands: Sender<Command>,
}

impl Permission {
    /// Starts following polkit on the system bus. `sink` gets every event, from
    /// another thread, and returns whether it still wants them.
    pub fn start(sink: impl Fn(Event) -> bool + Send + Sync + 'static) -> Permission {
        Permission::spawn(None, Arc::new(sink))
    }

    /// Starts following a polkit on a bus of the caller's
    pub fn start_on(
        connection: Connection,
        sink: impl Fn(Event) -> bool + Send + Sync + 'static,
    ) -> Permission {
        Permission::spawn(Some(connection), Arc::new(sink))
    }

    fn spawn(connection: Option<Connection>, sink: Arc<Sink>) -> Permission {
        let (commands, receiver) = async_channel::unbounded();
        let spawned = thread::Builder::new()
            .name("fluo-polkit".into())
            .spawn(move || {
                zbus::block_on(async {
                    let connection = match connection {
                        Some(connection) => connection,
                        None => match Connection::system().await {
                            Ok(connection) => connection,
                            Err(error) => {
                                eprintln!("fluo-polkit: cannot reach the system bus: {error}");
                                sink(Event::Failed("The system bus is not reachable".into()));
                                return;
                            }
                        },
                    };
                    if let Err(error) = run(connection, receiver, sink).await {
                        eprintln!("fluo-polkit: {error}");
                    }
                })
            });
        if let Err(error) = spawned {
            eprintln!("fluo-polkit: cannot start a thread: {error}");
        }
        Permission { commands }
    }

    /// Follows another action, and finds out whether it is already authorized,
    /// without asking the user. Returns false when it is not running.
    pub fn set_action(&self, action_id: &str) -> bool {
        self.commands
            .try_send(Command::Action(action_id.to_owned()))
            .is_ok()
    }

    /// Asks the user to authenticate, unless the action is authorized already.
    /// The result is reported as events. Returns false when it is not running.
    pub fn authorize(&self) -> bool {
        self.commands.try_send(Command::Authorize).is_ok()
    }
}

enum Input {
    Command(Command),
    Closed,
    /// polkit's actions or authorizations changed, which includes a temporary
    /// authorization running out
    Changed,
}

struct Worker {
    authority: AuthorityProxy<'static>,
    subject: Result<Subject, String>,
    sink: Arc<Sink>,
    action: Option<String>,
    authorized: bool,
    listening: bool,
}

async fn run(
    connection: Connection,
    commands: Receiver<Command>,
    sink: Arc<Sink>,
) -> zbus::Result<()> {
    let authority = AuthorityProxy::new(&connection).await?;
    let changed = authority.receive_changed().await?;
    let mut inputs = stream::select(
        commands
            .map(Input::Command)
            .chain(stream::once(async { Input::Closed }))
            .boxed_local(),
        changed.map(|_| Input::Changed).boxed_local(),
    );

    let mut worker = Worker {
        authority,
        // The program is named by the process, as polkit's own libraries do, so
        // that what the user authorizes holds for the calls that AccountsService
        // checks on the program's behalf
        subject: Subject::new_for_owner(std::process::id(), None, None)
            .map_err(|error| format!("Cannot tell polkit who is asking: {error}")),
        sink,
        action: None,
        authorized: false,
        listening: true,
    };
    while let Some(input) = inputs.next().await {
        match input {
            Input::Closed => break,
            Input::Command(Command::Action(action)) => {
                worker.action = Some(action);
                worker.refresh().await;
            }
            Input::Command(Command::Authorize) => worker.authorize().await,
            Input::Changed => worker.refresh().await,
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

    fn set_authorized(&mut self, authorized: bool) {
        if std::mem::replace(&mut self.authorized, authorized) != authorized {
            self.emit(Event::Authorized(authorized));
        }
    }

    async fn check(&self, interactive: bool) -> Result<AuthorizationResult, String> {
        let subject = self.subject.as_ref().map_err(Clone::clone)?;
        let action = self
            .action
            .as_ref()
            .ok_or_else(|| "There is no action to authorize".to_owned())?;
        let flags = if interactive {
            CheckAuthorizationFlags::AllowUserInteraction.into()
        } else {
            Default::default()
        };
        self.authority
            .check_authorization(subject, action, &HashMap::new(), flags, "")
            .await
            .map_err(|error| describe(&error))
    }

    /// Reads whether the action is authorized, without asking the user. polkit
    /// not answering means that it is not.
    async fn refresh(&mut self) {
        let authorized = matches!(self.check(false).await, Ok(result) if result.is_authorized);
        self.set_authorized(authorized);
    }

    async fn authorize(&mut self) {
        // Already unlocked
        if self.authorized {
            return;
        }
        self.emit(Event::Asking(true));
        let answer = self.check(true).await;
        self.emit(Event::Asking(false));
        match answer {
            Ok(result) if result.is_authorized => self.set_authorized(true),
            Ok(result) if result.details.contains_key("polkit.dismissed") => {}
            // Asking was allowed, and could not be done
            Ok(result) if result.is_challenge => self.emit(Event::Failed(
                "Nothing could ask for the password: no polkit agent is running".into(),
            )),
            Ok(_) => self.emit(Event::Failed("Not authorized".into())),
            Err(message) => self.emit(Event::Failed(message)),
        }
    }
}

/// What an error says, for the user
fn describe(error: &zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, description, _) => match description {
            Some(description) if !description.is_empty() => description.clone(),
            _ => name.to_string(),
        },
        zbus::Error::FDO(error) => match error.description() {
            Some(description) if !description.is_empty() => description.to_owned(),
            _ => error.name().to_string(),
        },
        other => other.to_string(),
    }
}
