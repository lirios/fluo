// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The locales that can be chosen: those installed on this system, and the one
//! that localed sets for it.

use std::process::Command;

use zbus::blocking::{Connection, Proxy};

/// The UTF-8 locales that glibc has compiled, sorted, as `ll_CC.UTF-8`
///
/// Setting a locale that is not installed makes applications fall back to
/// `C`, so only these are offered. There are none without `locale`.
pub fn installed() -> Vec<String> {
    Command::new("locale")
        .arg("-a")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| parse(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

/// The names of `locale -a`, of which only the UTF-8 ones are kept
fn parse(listing: &str) -> Vec<String> {
    let mut locales: Vec<String> = listing.lines().filter_map(utf8_name).collect();
    locales.sort();
    locales.dedup();
    locales
}

/// `it_IT.utf8` as `it_IT.UTF-8` and `sr_RS.utf8@latin` as `sr_RS.UTF-8@latin`
///
/// `C`, `POSIX` and the locales of other codesets are not language choices.
fn utf8_name(name: &str) -> Option<String> {
    let (name, modifier) = match name.trim().split_once('@') {
        Some((name, modifier)) => (name, Some(modifier)),
        None => (name.trim(), None),
    };
    let (base, codeset) = name.split_once('.')?;
    let utf8 = codeset.eq_ignore_ascii_case("utf8") || codeset.eq_ignore_ascii_case("utf-8");
    if !utf8 || base.is_empty() || base == "C" || base == "POSIX" {
        return None;
    }
    Some(match modifier {
        Some(modifier) => format!("{base}.UTF-8@{modifier}"),
        None => format!("{base}.UTF-8"),
    })
}

/// `LANG` of the system, as localed knows it, or an empty string
pub fn system() -> String {
    lookup()
        .inspect_err(|error| eprintln!("fluo-settings: cannot read the system locale: {error}"))
        .ok()
        .and_then(|locale| lang_of(&locale))
        .unwrap_or_default()
}

fn lookup() -> zbus::Result<Vec<String>> {
    let connection = Connection::system()?;
    let proxy = Proxy::new(
        &connection,
        "org.freedesktop.locale1",
        "/org/freedesktop/locale1",
        "org.freedesktop.locale1",
    )?;
    proxy.get_property("Locale")
}

fn lang_of(locale: &[String]) -> Option<String> {
    locale
        .iter()
        .find_map(|entry| entry.strip_prefix("LANG="))
        .filter(|lang| !lang.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_utf8_locales_only() {
        let listing = "C\nC.utf8\nPOSIX\nit_IT\nit_IT.iso88591\nit_IT.utf8\nde_DE.UTF-8\n\
                       sr_RS.utf8@latin\nsr_RS@latin\nde_DE.utf8\n";
        assert_eq!(
            parse(listing),
            ["de_DE.UTF-8", "it_IT.UTF-8", "sr_RS.UTF-8@latin"]
        );
    }

    #[test]
    fn an_empty_listing_has_no_locales() {
        assert!(parse("").is_empty());
    }

    #[test]
    fn reads_lang_from_localed() {
        let locale = vec![
            "LC_TIME=de_DE.UTF-8".to_owned(),
            "LANG=it_IT.UTF-8".to_owned(),
        ];
        assert_eq!(lang_of(&locale).as_deref(), Some("it_IT.UTF-8"));
        assert_eq!(lang_of(&["LANG=".to_owned()]), None);
        assert_eq!(lang_of(&[]), None);
    }
}
