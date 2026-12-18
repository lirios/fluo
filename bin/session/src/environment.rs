// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The environment the session gives to its children.
//!
//! It is kept here instead of in the process environment, which cannot be
//! changed safely once other threads run. Only the variables that find what is
//! installed are set there too, before any does.

use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

/// Set once the session runs under its own D-Bus session bus
pub(crate) const BUS_MARKER: &str = "FLUO_SESSION_BUS";

/// What the session sets for every child, and takes away from systemd on logout
pub(crate) const SESSION_VARIABLES: &[(&str, &str)] = &[
    ("XDG_CURRENT_DESKTOP", "Fluo"),
    ("XDG_SESSION_DESKTOP", "fluo"),
    ("DESKTOP_SESSION", "fluo"),
    ("XDG_SESSION_TYPE", "wayland"),
    ("QT_QPA_PLATFORM", "wayland"),
];

// Where the install directories go
const INSTALL_VARIABLES: &[&str] = &[
    "PATH",
    "XDG_DATA_DIRS",
    "LD_LIBRARY_PATH",
    "QML_IMPORT_PATH",
    "QT_PLUGIN_PATH",
];

/// Names in `XDG_CURRENT_DESKTOP`, for `OnlyShowIn` and `NotShowIn`
pub(crate) const DESKTOP_NAMES: &[&str] = &["Fluo"];

// They describe the login session of the desktop that Fluo runs in
const HOST_SESSION_VARIABLES: &[&str] = &["XDG_SESSION_ID", "XDG_SEAT", "XDG_VTNR"];

// Login-session specific, or not meant for other processes
const NOT_UPLOADED: &[&str] = &[
    "XDG_SEAT",
    "XDG_SESSION_CLASS",
    "XDG_SESSION_ID",
    "XDG_VTNR",
    "NOTIFY_SOCKET",
    "FLUO_READY_FD",
];

/// Where Fluo is installed, with Fluid and Settei next to it
#[derive(Clone, Debug, Default)]
pub(crate) struct InstallDirs {
    bin: Option<PathBuf>,
    lib: Option<PathBuf>,
    data: Option<PathBuf>,
    qml: Option<PathBuf>,
}

impl InstallDirs {
    /// The directories that `cargo xtask` built this program for
    fn from_build() -> Self {
        Self {
            bin: option_env!("FLUO_INSTALL_BINDIR").map(PathBuf::from),
            lib: option_env!("FLUO_INSTALL_LIBDIR").map(PathBuf::from),
            data: option_env!("FLUO_INSTALL_DATADIR").map(PathBuf::from),
            qml: option_env!("FLUO_INSTALL_QMLDIR").map(PathBuf::from),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Environment {
    vars: BTreeMap<OsString, OsString>,
    // Variables that exist only because of the install directories
    introduced: Vec<&'static str>,
}

impl Environment {
    /// The environment of this process, completed for the session
    pub(crate) fn from_process(nested: bool) -> Self {
        let mut env = Self::new(std::env::vars_os(), nested);
        env.add_install_dirs(&InstallDirs::from_build());
        env
    }

    pub(crate) fn new(vars: impl IntoIterator<Item = (OsString, OsString)>, nested: bool) -> Self {
        let mut env = Self {
            vars: vars.into_iter().collect(),
            introduced: Vec::new(),
        };
        env.set_defaults();
        for (name, value) in SESSION_VARIABLES {
            env.set(name, value);
        }
        // Children must not notify the service manager that started the session
        env.remove("NOTIFY_SOCKET");
        // A session started from one of our terminals needs a bus of its own
        env.remove(BUS_MARKER);
        if nested {
            for name in HOST_SESSION_VARIABLES {
                env.remove(name);
            }
        }
        env
    }

    // From the XDG Base Directory specification, when unset or empty
    fn set_defaults(&mut self) {
        let home = self.get("HOME").map(PathBuf::from);
        if let Some(home) = home {
            for (name, dir) in [
                ("XDG_DATA_HOME", ".local/share"),
                ("XDG_CONFIG_HOME", ".config"),
                ("XDG_CACHE_HOME", ".cache"),
            ] {
                if self.is_empty(name) {
                    self.set(name, home.join(dir));
                }
            }
        }
        if self.is_empty("XDG_DATA_DIRS") {
            self.set("XDG_DATA_DIRS", "/usr/local/share/:/usr/share/");
        }
        if self.is_empty("XDG_CONFIG_DIRS") {
            self.set("XDG_CONFIG_DIRS", "/etc/xdg");
        }
    }

    /// Makes what is installed under a prefix such as `/usr/local` be found,
    /// by us and by everything the session starts
    fn add_install_dirs(&mut self, dirs: &InstallDirs) {
        let plugins = dirs.lib.as_ref().map(|lib| lib.join("qt6/plugins"));
        // Programs and data of the prefix come before the system's, as usual.
        // Elsewhere what the environment already names wins.
        for (name, dir, first) in [
            ("PATH", &dirs.bin, true),
            ("XDG_DATA_DIRS", &dirs.data, true),
            // Fluid's QML plugins do not say where its libraries are
            ("LD_LIBRARY_PATH", &dirs.lib, false),
            ("QML_IMPORT_PATH", &dirs.qml, false),
            ("QT_PLUGIN_PATH", &plugins, false),
        ] {
            // The system already searches its own directories
            let Some(dir) = dir
                .as_deref()
                .filter(|dir| !is_system_dir(dir) && dir.is_dir())
            else {
                continue;
            };
            let value = match self.get(name).filter(|value| !value.is_empty()) {
                Some(value) if std::env::split_paths(value).any(|other| other == dir) => continue,
                Some(value) => {
                    let mut parts = [dir.as_os_str(), value];
                    if !first {
                        parts.reverse();
                    }
                    parts.join(OsStr::new(":"))
                }
                // A PATH of one directory would hide the system's programs
                None if name == "PATH" => continue,
                None => {
                    self.introduced.push(name);
                    dir.into()
                }
            };
            self.set(name, value);
        }
    }

    /// Gives this process the variables that find what is installed, as its
    /// children get them: settei looks for schemas in `XDG_DATA_DIRS`.
    ///
    /// # Safety
    ///
    /// No other thread may be running.
    pub(crate) unsafe fn export_install_dirs(&self) {
        for name in INSTALL_VARIABLES {
            if let Some(value) = self.get(name) {
                // SAFETY: the caller runs no other thread
                unsafe { std::env::set_var(name, value) };
            }
        }
    }

    /// The variables to take away from systemd on logout, besides
    /// [`SESSION_VARIABLES`]
    pub(crate) fn introduced(&self) -> &[&'static str] {
        &self.introduced
    }

    fn is_empty(&self, name: &str) -> bool {
        self.get(name).is_none_or(OsStr::is_empty)
    }

    pub(crate) fn get(&self, name: &str) -> Option<&OsStr> {
        self.vars.get(OsStr::new(name)).map(OsString::as_os_str)
    }

    pub(crate) fn get_str(&self, name: &str) -> Option<&str> {
        self.get(name)?.to_str().filter(|value| !value.is_empty())
    }

    pub(crate) fn set(&mut self, name: &str, value: impl AsRef<OsStr>) {
        self.vars.insert(name.into(), value.as_ref().to_os_string());
    }

    pub(crate) fn remove(&mut self, name: &str) {
        self.vars.remove(OsStr::new(name));
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.vars
            .iter()
            .map(|(name, value)| (name.as_os_str(), value.as_os_str()))
    }

    /// Variables for the D-Bus activation environment and systemd.
    ///
    /// Both take strings, so anything that is not UTF-8 is left out.
    pub(crate) fn upload(&self) -> Vec<(String, String)> {
        self.vars
            .iter()
            .filter_map(|(name, value)| Some((name.to_str()?, value.to_str()?)))
            .filter(|(name, _)| !NOT_UPLOADED.contains(name))
            // Shell functions are code, not settings
            .filter(|(name, _)| !name.starts_with("BASH_FUNC"))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }

    /// `$XDG_CONFIG_HOME` followed by `$XDG_CONFIG_DIRS`
    pub(crate) fn config_dirs(&self) -> Vec<PathBuf> {
        self.dirs("XDG_CONFIG_HOME", "XDG_CONFIG_DIRS")
    }

    /// `$XDG_DATA_HOME` followed by `$XDG_DATA_DIRS`
    pub(crate) fn data_dirs(&self) -> Vec<PathBuf> {
        self.dirs("XDG_DATA_HOME", "XDG_DATA_DIRS")
    }

    fn dirs(&self, home: &str, dirs: &str) -> Vec<PathBuf> {
        let mut list: Vec<PathBuf> = self.get(home).map(PathBuf::from).into_iter().collect();
        if let Some(dirs) = self.get(dirs) {
            list.extend(std::env::split_paths(dirs).filter(|dir| dir.is_absolute()));
        }
        list
    }

    /// Finds a program the way `execvp` would
    pub(crate) fn find_program(&self, program: &str) -> Option<PathBuf> {
        if program.contains('/') {
            let path = Path::new(program);
            return is_executable(path).then(|| path.to_path_buf());
        }
        std::env::split_paths(self.get("PATH")?)
            .map(|dir| dir.join(program))
            .find(|path| is_executable(path))
    }
}

fn is_system_dir(dir: &Path) -> bool {
    dir.starts_with("/usr") && !dir.starts_with("/usr/local")
}

fn is_executable(path: &Path) -> bool {
    use rustix::fs::{Access, access};

    path.is_file() && access(path, Access::EXEC_OK).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(vars: &[(&str, &str)], nested: bool) -> Environment {
        Environment::new(
            vars.iter().map(|(name, value)| (name.into(), value.into())),
            nested,
        )
    }

    #[test]
    fn fills_in_xdg_defaults() {
        let env = env(&[("HOME", "/home/me"), ("XDG_CONFIG_HOME", "")], false);
        assert_eq!(env.get_str("XDG_DATA_HOME"), Some("/home/me/.local/share"));
        assert_eq!(env.get_str("XDG_CONFIG_HOME"), Some("/home/me/.config"));
        assert_eq!(env.get_str("XDG_CACHE_HOME"), Some("/home/me/.cache"));
        assert_eq!(
            env.get_str("XDG_DATA_DIRS"),
            Some("/usr/local/share/:/usr/share/")
        );
        assert_eq!(env.get_str("XDG_CONFIG_DIRS"), Some("/etc/xdg"));
    }

    #[test]
    fn keeps_what_is_set() {
        let env = env(&[("HOME", "/h"), ("XDG_DATA_DIRS", "/opt/share")], false);
        assert_eq!(env.get_str("XDG_DATA_DIRS"), Some("/opt/share"));
        assert_eq!(
            env.data_dirs(),
            [PathBuf::from("/h/.local/share"), "/opt/share".into()]
        );
    }

    #[test]
    fn sets_the_session_variables() {
        let env = env(
            &[
                ("XDG_CURRENT_DESKTOP", "GNOME"),
                ("NOTIFY_SOCKET", "/run/notify"),
                (BUS_MARKER, "1"),
            ],
            false,
        );
        assert_eq!(env.get_str("XDG_CURRENT_DESKTOP"), Some("Fluo"));
        assert_eq!(env.get_str("XDG_SESSION_TYPE"), Some("wayland"));
        assert_eq!(env.get("NOTIFY_SOCKET"), None);
        assert_eq!(env.get(BUS_MARKER), None);
    }

    #[test]
    fn nested_sessions_drop_the_host_login_session() {
        let vars = [
            ("XDG_SESSION_ID", "3"),
            ("XDG_SEAT", "seat0"),
            ("XDG_VTNR", "2"),
        ];
        let nested = env(&vars, true);
        let login = env(&vars, false);
        for (name, _) in vars {
            assert_eq!(nested.get(name), None);
            assert!(login.get(name).is_some());
        }
    }

    #[test]
    fn upload_leaves_out_session_specific_variables() {
        let env = env(
            &[
                ("XDG_SESSION_ID", "3"),
                ("XDG_SESSION_CLASS", "user"),
                ("BASH_FUNC_foo%%", "() { :; }"),
                ("LANG", "it_IT.UTF-8"),
            ],
            false,
        );
        let names: Vec<_> = env.upload().into_iter().map(|(name, _)| name).collect();
        assert!(names.contains(&"LANG".to_owned()));
        assert!(names.contains(&"XDG_SESSION_TYPE".to_owned()));
        for name in ["XDG_SESSION_ID", "XDG_SESSION_CLASS", "BASH_FUNC_foo%%"] {
            assert!(!names.contains(&name.to_owned()), "{name}");
        }
    }

    fn install_dirs(prefix: &Path) -> InstallDirs {
        let dirs = InstallDirs {
            bin: Some(prefix.join("bin")),
            lib: Some(prefix.join("lib64")),
            data: Some(prefix.join("share")),
            qml: Some(prefix.join("lib64/qt6/qml")),
        };
        for dir in [&dirs.bin, &dirs.data, &dirs.qml].into_iter().flatten() {
            std::fs::create_dir_all(dir).unwrap();
        }
        dirs
    }

    #[test]
    fn adds_the_install_directories() {
        let prefix = tempfile::tempdir().unwrap();
        let dirs = install_dirs(prefix.path());
        let at = |dir: &str| prefix.path().join(dir).display().to_string();
        let mut env = env(
            &[("PATH", "/usr/bin"), ("QML_IMPORT_PATH", "/my/modules")],
            false,
        );
        env.add_install_dirs(&dirs);

        let path = format!("{}:/usr/bin", at("bin"));
        assert_eq!(env.get_str("PATH"), Some(path.as_str()));
        let data = format!("{}:/usr/local/share/:/usr/share/", at("share"));
        assert_eq!(env.get_str("XDG_DATA_DIRS"), Some(data.as_str()));
        let qml = format!("/my/modules:{}", at("lib64/qt6/qml"));
        assert_eq!(env.get_str("QML_IMPORT_PATH"), Some(qml.as_str()));
        assert_eq!(env.get_str("LD_LIBRARY_PATH"), Some(at("lib64").as_str()));
        // There are no plugins there
        assert_eq!(env.get("QT_PLUGIN_PATH"), None);
        assert_eq!(env.introduced(), ["LD_LIBRARY_PATH"]);

        // Nothing is named twice
        let before = env.clone();
        env.add_install_dirs(&dirs);
        assert_eq!(env, before);
    }

    #[test]
    fn leaves_the_system_directories_to_the_system() {
        let mut env = env(&[("PATH", "/bin")], false);
        let before = env.clone();
        env.add_install_dirs(&InstallDirs {
            bin: Some("/usr/bin".into()),
            lib: Some("/usr/lib".into()),
            data: Some("/usr/share".into()),
            qml: Some("/usr/lib/qt6/qml".into()),
        });
        assert_eq!(env, before);
    }

    #[test]
    fn finds_programs_in_path() {
        let env = env(&[("PATH", "/nonexistent:/bin:/usr/bin")], false);
        assert!(env.find_program("sh").is_some());
        assert!(env.find_program("/bin/sh").is_some());
        assert!(env.find_program("surely-not-a-program").is_none());
        assert!(env.find_program("/etc/hostname").is_none());
    }
}
