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
fn search_path(
    var: &impl Fn(&str) -> Option<OsString>,
    (home_var, home_default): (&str, &str),
    (dirs_var, dirs_default): (&str, &str),
) -> Vec<PathBuf> {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    let home = absolute(set(home_var))
        .or_else(|| absolute(set("HOME")).map(|home| home.join(home_default)));
    let dirs = set(dirs_var).unwrap_or_else(|| dirs_default.into());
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
}
