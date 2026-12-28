// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backends Fluo runs on, and how one is chosen.

mod tty;
mod winit;

use std::{
    error::Error,
    ffi::{OsStr, OsString},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
};

use crate::{ready::Ready, shell::Role};

/// Names the backend when there is no `--backend`
const BACKEND_VAR: &str = "FLUO_COMPOSITOR_BACKEND";
/// Names the file of screens to simulate when there is no `--screens`
const SCREENS_VAR: &str = "FLUO_COMPOSITOR_SCREENS";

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub(crate) kind: Kind,
    /// Runs the greeter instead of the shell, for greetd: see
    /// docs/architecture/greeter.md
    pub(crate) greeter: bool,
    /// The file that describes the screens to simulate, for the winit backend:
    /// see docs/architecture/outputs.md
    pub(crate) screens: Option<PathBuf>,
}

/// The value of an option given as `--name value` or `--name=value`, or
/// nothing if `arg` is another one.
fn value_of(
    name: &str,
    arg: &OsStr,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<Option<OsString>, String> {
    let Some(rest) = arg.as_encoded_bytes().strip_prefix(name.as_bytes()) else {
        return Ok(None);
    };
    match rest {
        [] => args
            .next()
            .map(Some)
            .ok_or_else(|| format!("{name} needs a value")),
        // A path may not be UTF-8
        [b'=', value @ ..] => Ok(Some(OsStr::from_bytes(value).to_owned())),
        _ => Ok(None),
    }
}

/// Chooses the backend from the arguments (without the program name), then
/// from `FLUO_COMPOSITOR_BACKEND`, then from what Fluo runs in: a window in
/// another desktop when it has a display, else a console. `--screens` and
/// `--greeter` are the only other arguments.
pub(crate) fn parse(
    args: impl IntoIterator<Item = OsString>,
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<Options, String> {
    let mut chosen = None;
    let mut greeter = false;
    let mut screens = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--greeter" {
            greeter = true;
        } else if let Some(name) = value_of("--backend", &arg, &mut args)? {
            chosen = Some(Kind::parse(&name.to_string_lossy())?);
        } else if let Some(path) = value_of("--screens", &arg, &mut args)? {
            if path.is_empty() {
                return Err("--screens needs a value".into());
            }
            screens = Some(PathBuf::from(path));
        } else {
            return Err(format!("unknown argument {}", arg.to_string_lossy()));
        }
    }
    let var = |name| var(name).filter(|value| !value.is_empty());
    let kind = match chosen {
        Some(kind) => kind,
        None => match var(BACKEND_VAR) {
            Some(name) => Kind::parse(&name.to_string_lossy())
                .map_err(|error| format!("{BACKEND_VAR}: {error}"))?,
            None => {
                let nested = ["WAYLAND_DISPLAY", "DISPLAY"]
                    .into_iter()
                    .any(|name| var(name).is_some());
                if nested { Kind::Winit } else { Kind::Tty }
            }
        },
    };
    let screens = match kind {
        Kind::Winit => screens.or_else(|| var(SCREENS_VAR).map(PathBuf::from)),
        Kind::Tty if screens.is_some() => {
            return Err("--screens only works with the winit backend".into());
        }
        // The variable may be there for nested sessions
        Kind::Tty => None,
    };
    Ok(Options {
        kind,
        greeter,
        screens,
    })
}

pub(crate) fn run(options: Options, ready: Ready) -> Result<(), Box<dyn Error>> {
    let role = if options.greeter {
        Role::Greeter
    } else {
        Role::Session
    };
    match options.kind {
        Kind::Winit => winit::run(ready, role, options.screens),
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
    fn screens_are_simulated_only_in_windows() {
        let screens = |given: &[&str], vars: &[(&str, &str)]| {
            parse(args(given), env(vars)).map(|options| options.screens)
        };
        let file = |name: &str| Ok(Some(PathBuf::from(name)));
        let nested = ("DISPLAY", ":0");
        let var = (SCREENS_VAR, "var.yaml");
        assert_eq!(screens(&[], &[nested]), Ok(None));
        assert_eq!(screens(&["--screens=a.yaml"], &[nested]), file("a.yaml"));
        assert_eq!(screens(&["--screens", "a.yaml"], &[nested]), file("a.yaml"));
        assert_eq!(screens(&[], &[nested, var]), file("var.yaml"));
        assert_eq!(screens(&["--screens=a"], &[nested, var]), file("a"));
        // On a console the argument is a mistake, and the variable is not
        assert!(screens(&["--screens=a.yaml"], &[]).is_err());
        assert_eq!(screens(&[], &[var]), Ok(None));
        assert!(screens(&["--screens"], &[nested]).is_err());
        assert!(screens(&["--screens="], &[nested]).is_err());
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
