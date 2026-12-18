// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backends Fluo runs on, and how one is chosen.

mod tty;
mod winit;

use std::{error::Error, ffi::OsString};

use crate::{ready::Ready, shell::Role};

/// Names the backend when there is no `--backend`
const BACKEND_VAR: &str = "FLUO_COMPOSITOR_BACKEND";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A window in another desktop
    Winit,
    /// A console, with Fluo as its login session's controller
    Tty,
}

impl Kind {
    const ALL: [(Kind, &'static str); 2] = [(Kind::Winit, "winit"), (Kind::Tty, "tty")];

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

/// What the command line and the environment ask for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) kind: Kind,
    /// Runs the greeter instead of the shell, for greetd: see
    /// docs/architecture/greeter.md
    pub(crate) greeter: bool,
}

/// Chooses the backend from the arguments (without the program name), then
/// from `FLUO_COMPOSITOR_BACKEND`, then from what Fluo runs in: a window in
/// another desktop when it has a display, else a console. `--greeter` is the
/// only other argument.
pub(crate) fn parse(
    args: impl IntoIterator<Item = OsString>,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<Options, String> {
    let mut chosen = None;
    let mut greeter = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let arg = arg
            .into_string()
            .map_err(|arg| format!("invalid argument {}", arg.to_string_lossy()))?;
        if arg == "--greeter" {
            greeter = true;
            continue;
        }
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
    let kind = match chosen {
        Some(kind) => kind,
        None => match var(BACKEND_VAR).filter(|name| !name.is_empty()) {
            Some(name) => Kind::parse(&name.to_string_lossy())
                .map_err(|error| format!("{BACKEND_VAR}: {error}"))?,
            None => {
                let nested = ["WAYLAND_DISPLAY", "DISPLAY"]
                    .into_iter()
                    .any(|name| var(name).is_some_and(|value| !value.is_empty()));
                if nested { Kind::Winit } else { Kind::Tty }
            }
        },
    };
    Ok(Options { kind, greeter })
}

pub(crate) fn run(options: Options, ready: Ready) -> Result<(), Box<dyn Error>> {
    let role = if options.greeter {
        Role::Greeter
    } else {
        Role::Session
    };
    match options.kind {
        Kind::Winit => winit::run(ready, role),
        Kind::Tty => tty::run(ready, role),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn select(
        args: impl IntoIterator<Item = OsString>,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Result<Kind, String> {
        parse(args, var).map(|options| options.kind)
    }

    /// Variables as a lookup, for the ones given and nothing else
    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            vars.iter()
                .find(|(var, _)| *var == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn the_argument_wins_over_the_environment() {
        let vars = [(BACKEND_VAR, "winit")];
        for given in [&["--backend=tty"][..], &["--backend", "tty"]] {
            assert_eq!(select(args(given), env(&vars)), Ok(Kind::Tty));
        }
        let vars = [(BACKEND_VAR, "tty"), ("WAYLAND_DISPLAY", "wayland-0")];
        assert_eq!(
            select(args(&["--backend=winit"]), env(&vars)),
            Ok(Kind::Winit)
        );
        // The last one wins
        assert_eq!(
            select(args(&["--backend=winit", "--backend=tty"]), env(&[])),
            Ok(Kind::Tty)
        );
    }

    #[test]
    fn the_environment_wins_over_detection() {
        let vars = [(BACKEND_VAR, "tty"), ("WAYLAND_DISPLAY", "wayland-0")];
        assert_eq!(select(args(&[]), env(&vars)), Ok(Kind::Tty));
        let vars = [(BACKEND_VAR, "winit")];
        assert_eq!(select(args(&[]), env(&vars)), Ok(Kind::Winit));
        // Empty is unset
        let vars = [(BACKEND_VAR, ""), ("DISPLAY", ":0")];
        assert_eq!(select(args(&[]), env(&vars)), Ok(Kind::Winit));
    }

    #[test]
    fn a_display_means_a_window_and_none_a_console() {
        assert_eq!(select(args(&[]), env(&[])), Ok(Kind::Tty));
        for var in ["WAYLAND_DISPLAY", "DISPLAY"] {
            assert_eq!(select(args(&[]), env(&[(var, "x")])), Ok(Kind::Winit));
            assert_eq!(select(args(&[]), env(&[(var, "")])), Ok(Kind::Tty));
        }
    }

    #[test]
    fn the_greeter_is_asked_for_with_an_argument() {
        let options = |given: &[&str]| parse(args(given), env(&[])).unwrap();
        assert!(!options(&[]).greeter);
        assert!(options(&["--greeter"]).greeter);
        // In any order, next to the backend
        let both = options(&["--greeter", "--backend", "winit"]);
        assert_eq!((both.kind, both.greeter), (Kind::Winit, true));
        let both = options(&["--backend=tty", "--greeter"]);
        assert_eq!((both.kind, both.greeter), (Kind::Tty, true));
        // The environment does not ask for it: a session must never become one
        let vars = [("FLUO_GREETER", "1")];
        assert!(!parse(args(&[]), env(&vars)).unwrap().greeter);
    }

    #[test]
    fn unknown_names_and_arguments_are_errors() {
        let error = select(args(&["--backend=x11"]), env(&[])).unwrap_err();
        assert!(error.contains("x11") && error.contains("tty"), "{error}");
        let error = select(args(&[]), env(&[(BACKEND_VAR, "x11")])).unwrap_err();
        assert!(error.starts_with(BACKEND_VAR), "{error}");
        assert!(select(args(&["--backend"]), env(&[])).is_err());
        assert!(select(args(&["--backends=winit"]), env(&[])).is_err());
        assert!(select(args(&["--verbose"]), env(&[])).is_err());
    }
}
