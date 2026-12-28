// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The XDG Base Directory specification, read from the process environment.

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// `$XDG_CONFIG_HOME` followed by `$XDG_CONFIG_DIRS`
pub fn config_dirs() -> Vec<PathBuf> {
    config_dirs_from(|name| env::var_os(name))
}

/// `$XDG_DATA_HOME` followed by `$XDG_DATA_DIRS`
pub fn data_dirs() -> Vec<PathBuf> {
    data_dirs_from(|name| env::var_os(name))
}

/// `$XDG_STATE_HOME`, or nothing without a home directory
pub fn state_home() -> Option<PathBuf> {
    home_dir(&|name| env::var_os(name), "XDG_STATE_HOME", ".local/state")
}

/// `$XDG_RUNTIME_DIR`, if it is set to an absolute path
pub fn runtime_dir() -> Option<PathBuf> {
    absolute(env::var_os("XDG_RUNTIME_DIR"))
}

fn config_dirs_from(var: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    search_path(
        &var,
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_CONFIG_DIRS", "/etc/xdg"),
    )
}

fn data_dirs_from(var: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    search_path(
        &var,
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
    )
}

// Unset or empty variables take the specification's defaults, and relative
// paths are ignored
fn home_dir(var: &impl Fn(&str) -> Option<OsString>, name: &str, default: &str) -> Option<PathBuf> {
    // An empty path is not absolute
    absolute(var(name)).or_else(|| absolute(var("HOME")).map(|home| home.join(default)))
}

// The same for a home directory followed by a list of others
fn search_path(
    var: &impl Fn(&str) -> Option<OsString>,
    (home_var, home_default): (&str, &str),
    (dirs_var, dirs_default): (&str, &str),
) -> Vec<PathBuf> {
    let home = home_dir(var, home_var, home_default);
    let dirs = var(dirs_var)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| dirs_default.into());
    home.into_iter()
        .chain(env::split_paths(&dirs).filter(|dir| dir.is_absolute()))
        .collect()
}

fn absolute(value: Option<OsString>) -> Option<PathBuf> {
    value
        .map(PathBuf::from)
        .filter(|path| Path::is_absolute(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(vars: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        move |name| {
            vars.iter()
                .find(|(var, _)| var == name)
                .map(|(_, value)| value.into())
        }
    }

    #[test]
    fn falls_back_to_the_defaults() {
        let vars = env(&[("HOME", "/home/user"), ("XDG_DATA_HOME", "")]);
        assert_eq!(
            data_dirs_from(&vars),
            [
                PathBuf::from("/home/user/.local/share"),
                "/usr/local/share".into(),
                "/usr/share".into()
            ]
        );
        assert_eq!(
            config_dirs_from(&vars),
            [PathBuf::from("/home/user/.config"), "/etc/xdg".into()]
        );
    }

    #[test]
    fn uses_what_is_set_and_ignores_relative_paths() {
        let vars = env(&[
            ("HOME", "/home/user"),
            ("XDG_DATA_HOME", "/data"),
            ("XDG_DATA_DIRS", "/a:relative:/b"),
            ("XDG_CONFIG_HOME", "relative"),
        ]);
        assert_eq!(
            data_dirs_from(&vars),
            [PathBuf::from("/data"), "/a".into(), "/b".into()]
        );
        assert_eq!(
            config_dirs_from(&vars),
            [PathBuf::from("/home/user/.config"), "/etc/xdg".into()]
        );
        assert!(data_dirs_from(env(&[])).len() == 2);
    }

    #[test]
    fn the_state_has_a_directory_of_its_own() {
        let state = |vars: &[(&str, &str)]| home_dir(&env(vars), "XDG_STATE_HOME", ".local/state");
        let home = ("HOME", "/home/user");
        let default = Some(PathBuf::from("/home/user/.local/state"));
        assert_eq!(state(&[home]), default);
        assert_eq!(state(&[home, ("XDG_STATE_HOME", "")]), default);
        assert_eq!(state(&[home, ("XDG_STATE_HOME", "relative")]), default);
        assert_eq!(state(&[home, ("XDG_STATE_HOME", "/s")]), Some("/s".into()));
        assert_eq!(state(&[]), None);
    }
}
