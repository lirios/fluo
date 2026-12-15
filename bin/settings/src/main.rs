// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `fluo-settings`, the settings application of Fluo,
//! `io.liri.Fluo.Settings`.

mod application;
mod cli;
mod dbus;
mod keyboard_layouts;
mod locales;
mod modules;
mod wallpapers;

use std::{env, process::ExitCode, sync::mpsc};

use clap::Parser;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QString, QStringList, QUrl};
use zbus::blocking::connection::Builder;

use crate::{application::Startup, cli::Cli, dbus::Instance, dbus::Request, modules::MODULES};

const MAIN_QML: &str = "qrc:/qt/qml/io/liri/Fluo/Settings/qml/Main.qml";

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.list_modules {
        for module in MODULES {
            println!("{module}");
        }
        return ExitCode::SUCCESS;
    }

    let (sender, requests) = mpsc::channel();
    // Keeps the name until the application quits
    let _connection = match dbus::claim(Builder::session, sender.clone()) {
        Ok(Instance::Primary(connection)) => Some(connection),
        Ok(Instance::Secondary(connection)) => {
            // Activation has nothing to ask of the one that is running
            if cli.dbus_service {
                return ExitCode::SUCCESS;
            }
            let request = Request {
                module: cli.module,
                token: activation_token(),
            };
            return match dbus::forward(&connection, &request) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("fluo-settings: cannot reach the running instance: {error}");
                    ExitCode::FAILURE
                }
            };
        }
        Err(error) => {
            eprintln!("fluo-settings: not reachable over D-Bus: {error}");
            if cli.dbus_service {
                return ExitCode::FAILURE;
            }
            None
        }
    };

    // The command line asks like a caller does. Qt reads the token of this
    // process from the environment by itself.
    if !cli.dbus_service {
        let request = Request {
            module: cli.module,
            token: None,
        };
        sender.send(request).expect("the receiver is alive");
    }
    application::set_startup(Startup {
        requests,
        service: cli.dbus_service,
    });
    run()
}

fn activation_token() -> Option<String> {
    ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .iter()
        .find_map(|name| env::var(name).ok())
        .filter(|token| !token.is_empty())
}

fn run() -> ExitCode {
    let mut app = QGuiApplication::new();
    let mut engine = QQmlApplicationEngine::new();
    // The Wayland application id
    QGuiApplication::set_desktop_file_name(&QString::from(dbus::NAME));

    if let Some(mut engine) = engine.as_mut() {
        // Where CMake installs Fluid and Fluo's modules, which the environment
        // of an activated service does not say. After the environment's own
        // directories, so that QML_IMPORT_PATH still wins.
        if let Some(dir) = option_env!("FLUO_INSTALL_QMLDIR") {
            let mut paths = cxx_qt_lib::QList::<QString>::from(&engine.as_ref().import_path_list());
            paths.append(QString::from(dir));
            engine
                .as_mut()
                .set_import_path_list(&QStringList::from(&paths));
        }
        engine
            .as_mut()
            .on_object_creation_failed(|_, _| std::process::exit(1))
            .release();
        engine.load(&QUrl::from(MAIN_QML));
    }

    match app.as_mut() {
        Some(app) => ExitCode::from(u8::try_from(app.exec()).unwrap_or(1)),
        None => ExitCode::FAILURE,
    }
}
