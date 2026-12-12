// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Email`: opens the user's mail client with a
//! `mailto:` URI.
//!
//! The client starts through fluo-session's launcher, so it gets the
//! session's environment and a scope of its own, like any other application.

use std::env;

use fluo_xdg::{base_dirs, mime_apps};
use zbus::{Connection, interface, message::Header, zvariant::ObjectPath};

use crate::{
    frontend,
    portal::{Error, OTHER, Options, OptionsExt, SUCCESS},
};

const MAILTO: &str = "x-scheme-handler/mailto";

const LAUNCHER: &str = "io.liri.Fluo.Launcher";
const LAUNCHER_PATH: &str = "/io/liri/Fluo/Launcher";
const LAUNCHER_NOT_FOUND: &str = "io.liri.Fluo.Launcher.Error.NotFound";

pub(crate) struct Email;

#[interface(name = "org.freedesktop.impl.portal.Email")]
impl Email {
    #[zbus(out_args("response", "results"))]
    async fn compose_email(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        _handle: ObjectPath<'_>,
        _app_id: &str,
        _parent_window: &str,
        options: Options,
    ) -> Result<(u32, Options), Error> {
        frontend::check(connection, &header).await?;
        let uri = mailto(&options);
        let response = match open(connection, &uri).await {
            Ok(()) => SUCCESS,
            Err(error) => {
                eprintln!("Cannot compose an email: {error}");
                OTHER
            }
        };
        Ok((response, Options::new()))
    }
}

/// Starts the first mail client that the launcher knows
async fn open(connection: &Connection, uri: &str) -> Result<(), String> {
    let desktops: Vec<String> = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
        .collect();
    let handlers = mime_apps::handlers(
        MAILTO,
        &desktops,
        &base_dirs::config_dirs(),
        &base_dirs::data_dirs(),
    );
    for app_id in &handlers {
        let call = connection
            .call_method(
                Some(LAUNCHER),
                LAUNCHER_PATH,
                Some(LAUNCHER),
                "LaunchApplication",
                &(app_id, vec![uri]),
            )
            .await;
        match call {
            Ok(_) => return Ok(()),
            // Gone since the lookup, or hidden: try the next one
            Err(zbus::Error::MethodError(name, _, _)) if name.as_str() == LAUNCHER_NOT_FOUND => {}
            Err(error) => return Err(format!("could not start {app_id}: {error}")),
        }
    }
    Err("there is no mail client".into())
}

/// A `mailto:` URI, as RFC 6068 describes it
fn mailto(options: &Options) -> String {
    let mut to: Vec<String> = options
        .string("address")
        .map(str::to_owned)
        .into_iter()
        .collect();
    to.extend(options.strings("addresses"));
    let mut uri = format!("mailto:{}", addresses(&to));

    let mut fields: Vec<(&str, String)> = Vec::new();
    for key in ["cc", "bcc"] {
        let list = options.strings(key);
        if !list.is_empty() {
            fields.push((key, addresses(&list)));
        }
    }
    for key in ["subject", "body"] {
        if let Some(text) = options.string(key).filter(|text| !text.is_empty()) {
            fields.push((key, encode(text, false)));
        }
    }
    // Not in RFC 6068, but what mail clients read
    for attachment in options.strings("attachments") {
        fields.push(("attachment", encode(&attachment, false)));
    }

    for (index, (key, value)) in fields.iter().enumerate() {
        uri.push(if index == 0 { '?' } else { '&' });
        uri.push_str(key);
        uri.push('=');
        uri.push_str(value);
    }
    uri
}

fn addresses(list: &[String]) -> String {
    let encoded: Vec<String> = list
        .iter()
        .map(|address| address.trim())
        .filter(|address| !address.is_empty())
        .map(|address| encode(address, true))
        .collect();
    encoded.join(",")
}

/// Percent-encodes all but unreserved characters, and `@` in addresses
fn encode(text: &str, address: bool) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~')
            || (address && byte == b'@');
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portal::owned;

    fn options(entries: &[(&str, zbus::zvariant::OwnedValue)]) -> Options {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.try_clone().unwrap()))
            .collect()
    }

    #[test]
    fn builds_the_uri_from_every_option() {
        let options = options(&[
            ("address", owned("a@example.org")),
            ("addresses", owned(vec!["b@example.org", " "])),
            ("cc", owned(vec!["c@example.org", "d@example.org"])),
            ("bcc", owned(vec!["e@example.org"])),
            ("subject", owned("Hi & bye?")),
            ("body", owned("Line 1\nLine 2 100%")),
            ("attachments", owned(vec!["file:///tmp/a b.txt"])),
        ]);
        assert_eq!(
            mailto(&options),
            "mailto:a@example.org,b@example.org\
             ?cc=c@example.org,d@example.org\
             &bcc=e@example.org\
             &subject=Hi%20%26%20bye%3F\
             &body=Line%201%0ALine%202%20100%25\
             &attachment=file%3A%2F%2F%2Ftmp%2Fa%20b.txt"
        );
    }

    #[test]
    fn addresses_cannot_add_fields() {
        let options = options(&[("address", owned("x@example.org?bcc=spy@example.org"))]);
        assert_eq!(
            mailto(&options),
            "mailto:x@example.org%3Fbcc%3Dspy@example.org"
        );
    }

    #[test]
    fn an_empty_request_opens_a_blank_message() {
        assert_eq!(mailto(&Options::new()), "mailto:");
    }
}
