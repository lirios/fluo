// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Account`: hands an application the user's name
//! and picture, once the user agreed in a dialog of the shell's.

use std::{path::Path, process::Command, thread};

use fluo_dialogs::{ACCOUNT, AccessRequest, ENDED, GRANTED};
use tokio::sync::{OnceCell, oneshot};
use zbus::{Connection, ObjectServer, interface, message::Header, zvariant::ObjectPath};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, owned},
    shell::Shell,
};

/// What an application may learn about the user
#[derive(Debug, PartialEq)]
struct User {
    /// The user name
    id: String,
    name: String,
    /// The `file:` URI of the picture, or empty
    image: String,
}

pub(crate) struct Account {
    shell: Shell,
    system: OnceCell<Connection>,
}

impl Account {
    pub(crate) fn new(shell: Shell) -> Self {
        Self {
            shell,
            system: OnceCell::new(),
        }
    }

    /// The user from AccountsService, or from the password database, which has
    /// no picture, when there is no such service
    async fn user(&self) -> Result<User, String> {
        let uid = rustix::process::getuid().as_raw();
        let account = async {
            let system = self.system.get_or_try_init(Connection::system).await?;
            fluo_accounts::find_user(system, uid).await
        };
        match account.await {
            Ok(props) if !props.user_name.is_empty() => Ok(User {
                name: props.display_name().to_owned(),
                image: picture(&props.icon_file),
                id: props.user_name,
            }),
            account => {
                if let Err(error) = account {
                    eprintln!("AccountsService did not describe the user: {error}");
                }
                // A thread of its own, as a source of accounts may be slow.
                // Methods run on zbus's executor, which has no blocking pool.
                let (sender, entry) = oneshot::channel();
                thread::spawn(move || sender.send(password_entry(uid)));
                entry.await.map_err(|error| error.to_string())?
            }
        }
    }
}

#[interface(name = "org.freedesktop.impl.portal.Account")]
impl Account {
    #[allow(clippy::too_many_arguments)]
    #[zbus(out_args("response", "results"))]
    async fn get_user_information(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        #[zbus(object_server)] server: &ObjectServer,
        handle: ObjectPath<'_>,
        app_id: String,
        _window: &str,
        options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let user = match self.user().await {
            Ok(user) => user,
            Err(error) => {
                eprintln!("Cannot tell who the user is: {error}");
                return Ok((OTHER, Options::new()));
            }
        };
        let request = AccessRequest {
            app_id,
            kind: ACCOUNT.to_owned(),
            subject: user.name.clone(),
            image: user.image.clone(),
            body: options.string("reason").unwrap_or_default().to_owned(),
            ..AccessRequest::default()
        };

        let id = self.shell.next_id();
        let asked = self.shell.dialogs().access_dialog(id, &request);
        let answer = self
            .shell
            .ask(connection, server, &header, &handle, id, asked)
            .await?;
        let Some((response, _)) = answer else {
            return Ok((OTHER, Options::new()));
        };
        let mut results = Options::new();
        if response == GRANTED {
            results.insert("id".to_owned(), owned(user.id));
            results.insert("name".to_owned(), owned(user.name));
            results.insert("image".to_owned(), owned(user.image));
        }
        Ok((response.min(ENDED), results))
    }
}

/// The URI of the picture at `path`, if there is one
fn picture(path: &str) -> String {
    let path = Path::new(path);
    if path.is_absolute() && path.is_file() {
        file_uri(&path.to_string_lossy())
    } else {
        String::new()
    }
}

fn file_uri(path: &str) -> String {
    let mut uri = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// What `getent` says of `uid`, which asks every source of accounts
fn password_entry(uid: u32) -> Result<User, String> {
    let output = Command::new("getent")
        .args(["passwd", &uid.to_string()])
        .output()
        .map_err(|error| format!("cannot run getent: {error}"))?;
    parse_entry(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| format!("there is no user {uid}"))
}

/// A line of `passwd`: the real name is the first part of the fifth field
fn parse_entry(line: &str) -> Option<User> {
    let fields: Vec<&str> = line.trim_end().split(':').collect();
    let [id, _, _, _, gecos, _, _] = fields[..] else {
        return None;
    };
    let name = gecos.split(',').next().filter(|name| !name.is_empty());
    Some(User {
        id: id.to_owned(),
        name: name.unwrap_or(id).to_owned(),
        image: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_password_database() {
        let user = |name: &str| User {
            id: "ann".into(),
            name: name.into(),
            image: String::new(),
        };
        let entry = "ann:x:1000:1000:Ann Lee,Room 1:/home/ann:/bin/sh\n";
        assert_eq!(parse_entry(entry), Some(user("Ann Lee")));
        assert_eq!(
            parse_entry("ann:x:1000:1000::/home/ann:/bin/sh"),
            Some(user("ann"))
        );
        assert_eq!(parse_entry(""), None);
    }

    #[test]
    fn encodes_the_path_of_the_picture() {
        assert_eq!(file_uri("/a b/#1.png"), "file:///a%20b/%231.png");
    }
}
