// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Builds Fluo with cargo, assembles the QML modules and compiles the shaders
//! around what it builds, then tests or installs it.
//!
//! Environment:
//! - `QMAKE`: the Qt 6 qmake to use (default: `qmake6`, then `qmake`).
//! - `PREFIX`, `DESTDIR`: as `--prefix` and `--destdir`.
//! - `CARGO_TARGET_DIR`: where to build (default: `target`).

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{self, Component, Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Args, Parser, Subcommand};

/// The URIs of the QML modules in imports/
const MODULES: [&str; 10] = [
    "Fluo.Compositor",
    "Fluo.Dialogs",
    "Fluo.ScreenLabels",
    "Fluo.Services.AccountsService",
    "Fluo.Services.Audio",
    "Fluo.Services.Brightness",
    "Fluo.Services.Computer",
    "Fluo.Services.Polkit",
    "Fluo.Services.Screens",
    "Fluo.Session",
];
const PROGRAMS: [&str; 3] = ["fluo-compositor", "fluo-session", "fluo-settings"];
const PORTAL: &str = "xdg-desktop-portal-fluo";
const SHADERS: [&str; 1] = ["reveal.frag"];
const SCHEMA_COMPILER: &str = "settei-compile-schemas";

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Build, test and install Fluo")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build the programs, the QML modules and the shaders
    Build(Options),
    /// Build, then run the tests of the QML modules
    Test(Options),
    /// Build and install Fluo
    Install(Install),
}

#[derive(Args)]
struct Options {
    /// Build without optimizations
    #[arg(long)]
    debug: bool,

    /// Fail if Cargo.lock needs a change
    #[arg(long)]
    locked: bool,

    #[command(flatten)]
    dirs: Dirs,
}

/// Where Fluo is installed, which the build also needs to know
#[derive(Args)]
struct Dirs {
    /// Installation prefix
    #[arg(long, env = "PREFIX", default_value = "/usr/local")]
    prefix: PathBuf,

    /// Programs; relative to the prefix unless absolute
    #[arg(long, default_value = "bin")]
    bindir: PathBuf,

    /// Programs that only other programs run; relative to the prefix unless
    /// absolute
    #[arg(long, default_value = "libexec")]
    libexecdir: PathBuf,

    /// Libraries; relative to the prefix unless absolute [default: lib or lib64,
    /// as the distribution expects]
    #[arg(long)]
    libdir: Option<PathBuf>,

    /// Data files; relative to the prefix unless absolute
    #[arg(long, default_value = "share")]
    datadir: PathBuf,

    /// QML modules; relative to the prefix unless absolute [default:
    /// <libdir>/qt6/qml]
    #[arg(long)]
    qmldir: Option<PathBuf>,

    /// systemd user units; relative to the prefix unless absolute
    #[arg(long, default_value = "lib/systemd/user")]
    systemd_user_unit_dir: PathBuf,
}

#[derive(Args)]
struct Install {
    #[command(flatten)]
    options: Options,

    /// Directory to install under, for packaging
    #[arg(long, env = "DESTDIR")]
    destdir: Option<PathBuf>,

    /// Install what `cargo xtask build` has built, with the same options
    #[arg(long)]
    no_build: bool,
}

/// The absolute paths of the directories in [`Dirs`]
struct Layout {
    prefix: PathBuf,
    bin: PathBuf,
    libexec: PathBuf,
    lib: PathBuf,
    data: PathBuf,
    qml: PathBuf,
    systemd_user_units: PathBuf,
}

impl Layout {
    fn new(dirs: &Dirs) -> Result<Self, String> {
        let prefix = absolute(&dirs.prefix)?;
        let libdir = dirs
            .libdir
            .clone()
            .unwrap_or_else(|| default_libdir(&prefix));
        let qmldir = dirs
            .qmldir
            .clone()
            .unwrap_or_else(|| libdir.join("qt6/qml"));
        Ok(Self {
            bin: prefix.join(&dirs.bindir),
            libexec: prefix.join(&dirs.libexecdir),
            lib: prefix.join(libdir),
            data: prefix.join(&dirs.datadir),
            qml: prefix.join(qmldir),
            systemd_user_units: prefix.join(&dirs.systemd_user_unit_dir),
            prefix,
        })
    }
}

fn main() -> ExitCode {
    match run(Cli::parse().task) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run(task: Task) -> Result<(), String> {
    let workspace = Workspace::new()?;
    match task {
        Task::Build(options) => workspace.build(&options, &Layout::new(&options.dirs)?),
        Task::Test(options) => workspace.test(&options, &Layout::new(&options.dirs)?),
        Task::Install(install) => workspace.install(&install),
    }
}

struct Workspace {
    root: PathBuf,
    target: PathBuf,
}

impl Workspace {
    fn new() -> Result<Self, String> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or("xtask is not inside the workspace")?
            .to_path_buf();
        let target = match env::var_os("CARGO_TARGET_DIR") {
            Some(dir) => absolute(Path::new(&dir))?,
            None => root.join("target"),
        };
        Ok(Self { root, target })
    }

    /// Where cargo puts what it builds
    fn output_dir(&self, options: &Options) -> PathBuf {
        self.target
            .join(if options.debug { "debug" } else { "release" })
    }

    /// The QML import path of the built modules
    fn import_dir(&self, options: &Options) -> PathBuf {
        self.output_dir(options).join("qml")
    }

    fn shader_dir(&self, options: &Options) -> PathBuf {
        self.output_dir(options).join("shaders")
    }

    fn cargo(&self, subcommand: &str, options: &Options, layout: &Layout) -> Command {
        let mut command = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command
            .current_dir(&self.root)
            // Both cargo and cxx-qt must agree on where things go
            .env("CARGO_TARGET_DIR", &self.target)
            .env_remove("CXX_QT_EXPORT_DIR")
            // The shell only takes calls for dialogs from the portal where it
            // is installed. fluo-session puts the other directories in the
            // session's environment, and fluo-settings looks for QML modules
            .env("FLUO_PORTAL_PATH", layout.libexec.join(PORTAL))
            .env("FLUO_INSTALL_BINDIR", &layout.bin)
            .env("FLUO_INSTALL_LIBDIR", &layout.lib)
            .env("FLUO_INSTALL_DATADIR", &layout.data)
            .env("FLUO_INSTALL_QMLDIR", &layout.qml)
            .arg(subcommand);
        if !options.debug {
            command.arg("--release");
        }
        if options.locked {
            command.arg("--locked");
        }
        command
    }

    fn build(&self, options: &Options, layout: &Layout) -> Result<(), String> {
        check(
            self.cargo("build", options, layout)
                .args(["--workspace", "--exclude", "xtask"]),
        )?;
        self.assemble_modules(options)?;
        self.compile_shaders(options)?;
        self.write_prefix_script(options, layout)
    }

    /// Puts each plugin next to the qmldir and the qmltypes that cxx-qt wrote
    fn assemble_modules(&self, options: &Options) -> Result<(), String> {
        for uri in MODULES {
            let path = uri.replace('.', "/");
            let library = plugin_file(uri);
            let exported = self.target.join("cxxqt/qml_modules").join(&path);
            let module = self.import_dir(options).join(&path);

            create_dir(&module)?;
            copy(
                &self.output_dir(options).join(&library),
                &module.join(&library),
            )?;
            copy(&exported.join("qmldir"), &module.join("qmldir"))?;
            copy(
                &exported.join("plugin.qmltypes"),
                &module.join("plugin.qmltypes"),
            )?;
        }
        Ok(())
    }

    fn compile_shaders(&self, options: &Options) -> Result<(), String> {
        let qsb = find_qt_tool("qsb").ok_or("the qsb tool of Qt Shader Tools was not found")?;
        let output = self.shader_dir(options);
        create_dir(&output)?;
        for shader in SHADERS {
            check(
                Command::new(&qsb)
                    .args(["--qt6", "-o"])
                    .arg(output.join(format!("{shader}.qsb")))
                    .arg(self.root.join("shell/Shaders").join(shader)),
            )?;
        }
        Ok(())
    }

    /// The script that sets up a shell for a prefix that the system does not
    /// search
    fn write_prefix_script(&self, options: &Options, layout: &Layout) -> Result<(), String> {
        let template = self.root.join("data/prefix.sh.in");
        let quoted = |dir: &Path| dir.display().to_string().replace('\'', "'\\''");
        configure(
            &template,
            &self.output_dir(options).join("prefix.sh"),
            &[
                ("BINDIR", quoted(&layout.bin)),
                ("LIBDIR", quoted(&layout.lib)),
                ("DATADIR", quoted(&layout.data)),
                ("QMLDIR", quoted(&layout.qml)),
                ("PLUGINSDIR", quoted(&layout.lib.join("qt6/plugins"))),
            ],
        )
    }

    fn test(&self, options: &Options, layout: &Layout) -> Result<(), String> {
        self.build(options, layout)?;
        check(
            self.cargo("test", options, layout)
                .args(["--package", "fluo-qml-tests", "--no-fail-fast"])
                .env("FLUO_QML_DIR", self.import_dir(options)),
        )
    }

    fn install(&self, install: &Install) -> Result<(), String> {
        let options = &install.options;
        let layout = Layout::new(&options.dirs)?;
        if !install.no_build {
            self.build(options, &layout)?;
        }

        let destination = |dir: &Path| -> Result<PathBuf, String> {
            match &install.destdir {
                Some(destdir) => Ok(absolute(destdir)?.join(
                    dir.components()
                        .filter(|c| matches!(c, Component::Normal(_)))
                        .collect::<PathBuf>(),
                )),
                None => Ok(dir.to_path_buf()),
            }
        };
        let output = self.output_dir(options);
        let data = destination(&layout.data)?;
        let units = destination(&layout.systemd_user_units)?;

        for program in PROGRAMS {
            install_file(&output.join(program), &destination(&layout.bin)?, 0o755)?;
        }
        // Only D-Bus activation starts the portal
        install_file(&output.join(PORTAL), &destination(&layout.libexec)?, 0o755)?;

        for uri in MODULES {
            let path = uri.replace('.', "/");
            let module = self.import_dir(options).join(&path);
            let installed = destination(&layout.qml.join(&path))?;
            install_file(&module.join(plugin_file(uri)), &installed, 0o755)?;
            install_file(&module.join("qmldir"), &installed, 0o644)?;
            install_file(&module.join("plugin.qmltypes"), &installed, 0o644)?;
        }

        // Data files that name the installed programs
        let values = [
            ("BINDIR", layout.bin.display().to_string()),
            ("LIBEXECDIR", layout.libexec.display().to_string()),
        ];
        for (source, dir) in [
            // A sample to copy to /etc/greetd: see docs/architecture/greeter.md
            ("data/greetd/config.toml", data.join("fluo/greetd")),
            (
                "data/applications/io.liri.Fluo.Settings.desktop",
                data.join("applications"),
            ),
            (
                "data/applications/io.liri.Fluo.Settings.service",
                data.join("dbus-1/services"),
            ),
            (
                "data/portal/org.freedesktop.impl.portal.desktop.fluo.service",
                data.join("dbus-1/services"),
            ),
            ("data/portal/xdg-desktop-portal-fluo.service", units.clone()),
            (
                "data/wayland-sessions/fluo.desktop",
                data.join("wayland-sessions"),
            ),
        ] {
            let template = self.root.join(format!("{source}.in"));
            let name = Path::new(source).file_name().ok_or("not a file")?;
            let installed = dir.join(name);
            println!("Installing: {}", installed.display());
            create_dir(&dir)?;
            configure(&template, &installed, &values)?;
            set_mode(&installed, 0o644)?;
        }

        // xdg-desktop-portal reads .portal files only from its own data
        // directory, or from $XDG_DESKTOP_PORTAL_DIR: see
        // docs/architecture/portal.md
        install_file(
            &self.root.join("data/portal/fluo.portal"),
            &data.join("xdg-desktop-portal/portals"),
            0o644,
        )?;
        install_file(
            &self.root.join("data/portal/fluo-portals.conf"),
            &data.join("xdg-desktop-portal"),
            0o644,
        )?;
        for unit in ["fluo-session.target", "fluo-session-shutdown.target"] {
            install_file(&self.root.join("data/systemd").join(unit), &units, 0o644)?;
        }

        install_tree(
            &self.root.join("shell"),
            &data.join("fluo/shell"),
            &["Shaders"],
        )?;
        for shader in SHADERS {
            install_file(
                &self.shader_dir(options).join(format!("{shader}.qsb")),
                &data.join("fluo/shell/Shaders"),
                0o644,
            )?;
        }
        install_tree(
            &self.root.join("wallpapers"),
            &data.join("fluo/wallpapers"),
            &[],
        )?;

        // Settei looks for settei-schemas.compiled in <datadir>/settei/schemas,
        // so install the schemas there and compile them
        let schemas = data.join("settei/schemas");
        install_tree(&self.root.join("data/settings"), &schemas, &[])?;
        compile_schemas(&destination(&layout.bin)?, &schemas);
        println!(
            "Installed Fluo under {}",
            destination(&layout.prefix)?.display()
        );
        Ok(())
    }
}

/// Compiles every schema in `dir`, those of other projects too, with the
/// compiler installed next to Fluo or else the system's. Fluo is installed all
/// the same when it cannot.
fn compile_schemas(bin: &Path, dir: &Path) {
    let installed = bin.join(SCHEMA_COMPILER);
    let compiler = installed
        .is_file()
        .then_some(installed)
        .or_else(|| find_program(SCHEMA_COMPILER));
    let Some(compiler) = compiler else {
        eprintln!("warning: {SCHEMA_COMPILER} not found; schemas not compiled");
        return;
    };
    if let Err(message) = check(Command::new(compiler).arg("--targetdir").arg(dir).arg(dir)) {
        eprintln!("warning: {message}");
    }
}

/// The file of the plugin of the module `uri`, as cxx-qt names it in the qmldir
fn plugin_file(uri: &str) -> String {
    format!(
        "{}{}{}",
        env::consts::DLL_PREFIX,
        uri.replace('.', "_"),
        env::consts::DLL_SUFFIX
    )
}

/// Writes `template` to `to`, with each `@NAME@` replaced by its value
fn configure(template: &Path, to: &Path, values: &[(&str, String)]) -> Result<(), String> {
    let mut text = fs::read_to_string(template)
        .map_err(|e| format!("cannot read {}: {e}", template.display()))?;
    for (name, value) in values {
        text = text.replace(&format!("@{name}@"), value);
    }
    fs::write(to, text).map_err(|e| format!("cannot write {}: {e}", to.display()))
}

/// Installs the files below `from`, except hidden files, documentation and the
/// entries of `from` named in `skip`
fn install_tree(from: &Path, to: &Path, skip: &[&str]) -> Result<(), String> {
    let read_error = |e| format!("cannot read {}: {e}", from.display());
    create_dir(to)?;
    for entry in fs::read_dir(from).map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with('.') || text == "README.md" || skip.contains(&text.as_ref()) {
            continue;
        }
        if entry.path().is_dir() {
            install_tree(&entry.path(), &to.join(&name), &[])?;
        } else {
            install_file(&entry.path(), to, 0o644)?;
        }
    }
    Ok(())
}

/// The library directory that CMake's GNUInstallDirs would choose, which is
/// what the other Liri projects install to
fn default_libdir(prefix: &Path) -> PathBuf {
    let exists = |path: &str| Path::new(path).exists();
    if !cfg!(target_os = "linux") || exists("/etc/alpine-release") || exists("/etc/arch-release") {
        return "lib".into();
    }
    // Debian has a directory per architecture, but only under /usr
    if exists("/etc/debian_version") {
        let triplet = match env::consts::ARCH {
            "x86" => "i386-linux-gnu".to_owned(),
            "arm" => "arm-linux-gnueabihf".to_owned(),
            arch => format!("{arch}-linux-gnu"),
        };
        return if prefix == Path::new("/usr") {
            Path::new("lib").join(triplet)
        } else {
            "lib".into()
        };
    }
    if cfg!(target_pointer_width = "64") {
        "lib64".into()
    } else {
        "lib".into()
    }
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    path::absolute(path).map_err(|e| format!("invalid path {}: {e}", path.display()))
}

fn check(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed: {status}"))
    }
}

fn find_program(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}

/// A tool of Qt, which most distributions leave out of `PATH`
fn find_qt_tool(name: &str) -> Option<PathBuf> {
    let query = |qmake: &OsStr, variable: &str| {
        let output = Command::new(qmake)
            .args(["-query", variable])
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        Some(PathBuf::from(String::from_utf8(output.stdout).ok()?.trim()))
    };
    let qmakes = match env::var_os("QMAKE") {
        Some(qmake) => vec![qmake],
        None => vec!["qmake6".into(), "qmake".into()],
    };
    qmakes
        .iter()
        .flat_map(|qmake| {
            ["QT_HOST_BINS", "QT_HOST_LIBEXECS"]
                .iter()
                .filter_map(|variable| query(qmake, variable))
        })
        .map(|dir| dir.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
        .find(|tool| tool.is_file())
        .or_else(|| find_program(name))
}

fn create_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))
}

/// Replaces `to` rather than writing into it, as it may be a program or library
/// that is in use
fn copy(from: &Path, to: &Path) -> Result<(), String> {
    let mut partial = to.as_os_str().to_owned();
    partial.push(".partial");
    fs::copy(from, &partial)
        .and_then(|_| fs::rename(&partial, to))
        .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))
}

fn install_file(file: &Path, dir: &Path, mode: u32) -> Result<(), String> {
    let name = file.file_name().ok_or("not a file")?;
    let destination = dir.join(name);
    println!("Installing: {}", destination.display());
    create_dir(dir)?;
    copy(file, &destination)?;
    set_mode(&destination, mode)
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|e| format!("cannot set the permissions of {}: {e}", path.display()))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), String> {
    Ok(())
}
