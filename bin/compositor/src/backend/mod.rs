// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backends Fluo runs on, and how one is chosen.

mod winit;

use std::{error::Error, ffi::OsString};

use crate::ready::Ready;

/// Names the backend when there is no `--backend`
const BACKEND_VAR: &str = "FLUO_COMPOSITOR_BACKEND";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A window in another desktop
    Winit,
}

impl Kind {
    const ALL: [(Kind, &'static str); 1] = [(Kind::Winit, "winit")];

    fn parse(name: &str) -> Result<Kind, String> {
        Kind::ALL
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(kind, _)| *kind)
            .ok_or_else(|| {
                let known: Vec<_> = Kind::ALL.iter().map(|(_, name)| *name).collect();
                format!(
                    "unknown backend \"{name}\", expected one of: {}",
                    known.join(", ")
                )
            })
    }
}

/// Chooses the backend from the arguments (without the program name), then
/// from `FLUO_COMPOSITOR_BACKEND`, then from what Fluo runs in.
pub(crate) fn select(
    args: impl IntoIterator<Item = OsString>,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<Kind, String> {
    let mut chosen = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg
            .into_string()
            .map_err(|arg| format!("invalid argument {}", arg.to_string_lossy()))?;
        let name = match arg.strip_prefix("--backend") {
            Some("") => args
                .next()
                .ok_or("--backend needs a value")?
                .to_string_lossy()
                .into_owned(),
            Some(value) if value.starts_with('=') => value[1..].to_owned(),
            _ => return Err(format!("unknown argument {arg}")),
        };
        chosen = Some(Kind::parse(&name)?);
    }
    if let Some(kind) = chosen {
        return Ok(kind);
    }
    if let Some(name) = var(BACKEND_VAR).filter(|name| !name.is_empty()) {
        return Kind::parse(&name.to_string_lossy())
            .map_err(|error| format!("{BACKEND_VAR}: {error}"));
    }
    Ok(Kind::Winit)
}

pub(crate) fn run(kind: Kind, ready: Ready) -> Result<(), Box<dyn Error>> {
    match kind {
        Kind::Winit => winit::run(ready),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn env(value: Option<&str>) -> impl Fn(&str) -> Option<OsString> {
        let value = value.map(OsString::from);
        move |name| {
            assert_eq!(name, BACKEND_VAR);
            value.clone()
        }
    }

    #[test]
    fn the_argument_wins_over_the_environment() {
        for given in [&["--backend=winit"][..], &["--backend", "winit"]] {
            assert_eq!(select(args(given), env(Some("other"))), Ok(Kind::Winit));
        }
    }

    #[test]
    fn the_environment_wins_over_detection() {
        assert_eq!(select(args(&[]), env(Some("winit"))), Ok(Kind::Winit));
        // Empty is unset
        assert_eq!(select(args(&[]), env(Some(""))), Ok(Kind::Winit));
        assert_eq!(select(args(&[]), env(None)), Ok(Kind::Winit));
    }

    #[test]
    fn unknown_names_and_arguments_are_errors() {
        let error = select(args(&["--backend=x11"]), env(None)).unwrap_err();
        assert!(error.contains("x11") && error.contains("winit"), "{error}");
        let error = select(args(&[]), env(Some("x11"))).unwrap_err();
        assert!(error.starts_with(BACKEND_VAR), "{error}");
        assert!(select(args(&["--backend"]), env(None)).is_err());
        assert!(select(args(&["--backends=winit"]), env(None)).is_err());
        assert!(select(args(&["--verbose"]), env(None)).is_err());
    }
}
