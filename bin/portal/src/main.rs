// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fluo's backend for xdg-desktop-portal. It asks the shell for the dialogs.
//! See docs/architecture/portal.md.

mod access;
mod account;
mod app_chooser;
mod background;
mod dynamic_launcher;
mod email;
mod files;
mod frontend;
mod inhibit;
mod lockdown;
mod notification;
mod portal;
mod request;
mod settings;
mod shell;
mod toplevels;
mod usb;
mod wallpaper;

use std::{process::ExitCode, sync::Arc};

use clap::Parser;
use futures_util::StreamExt;
use tokio::signal::unix::{SignalKind, signal};
use zbus::{
    Connection,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
};

use crate::portal::{NAME, PATH};

/// Fluo's backend for xdg-desktop-portal
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Take over from the backend that is running
    #[arg(long)]
    replace: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("xdg-desktop-portal-fluo: {error}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(cli.replace)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xdg-desktop-portal-fluo: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run(replace: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut terminate = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;

    let connection = Connection::session().await?;
    let server = connection.object_server();
    let app_states = toplevels::watch();
    let shell = shell::Shell::new(&connection).await?;
    server.at(PATH, access::Access::new(shell.clone())).await?;
    server
        .at(PATH, app_chooser::AppChooser::new(shell.clone()))
        .await?;
    server.at(PATH, usb::Usb::new(shell.clone())).await?;
    server
        .at(PATH, account::Account::new(shell.clone()))
        .await?;
    server
        .at(
            PATH,
            background::Background::new(app_states.clone(), shell.clone()),
        )
        .await?;
    server.at(PATH, email::Email).await?;
    let inhibit = inhibit::Inhibit::default();
    let inhibitors = inhibit.requests();
    let monitors = inhibit.monitors();
    let status = inhibit.status();
    server.at(PATH, inhibit).await?;
    let files = Arc::new(files::Files::new());
    let notification = notification::Notification::new(&connection, files.clone()).await?;
    server.at(PATH, notification).await?;
    let (settings, changes) = settings::Settings::load();
    server.at(PATH, settings).await?;
    server
        .at(PATH, wallpaper::Wallpaper::load(shell.clone()))
        .await?;
    server
        .at(PATH, dynamic_launcher::DynamicLauncher::new(shell, files))
        .await?;
    let (lockdown, locked) = lockdown::Lockdown::load();
    server.at(PATH, lockdown).await?;
    tokio::spawn(background::follow(connection.clone(), app_states));
    tokio::spawn(settings::follow(connection.clone(), changes));
    tokio::spawn(lockdown::follow(connection.clone(), locked));
    tokio::spawn(notification::follow(connection.clone()));
    tokio::spawn(inhibit::release_when_gone(
        connection.clone(),
        inhibitors,
        monitors,
        status,
    ));

    let dbus = DBusProxy::new(&connection).await?;
    let mut lost = dbus.receive_name_lost().await?;
    let mut flags = RequestNameFlags::AllowReplacement | RequestNameFlags::DoNotQueue;
    if replace {
        flags |= RequestNameFlags::ReplaceExisting;
    }
    let taken = || format!("another backend owns {NAME}; --replace takes over").into();
    match connection.request_name_with_flags(NAME, flags).await {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => {}
        Ok(RequestNameReply::Exists | RequestNameReply::InQueue) | Err(zbus::Error::NameTaken) => {
            return Err(taken());
        }
        Err(error) => return Err(error.into()),
    }

    loop {
        tokio::select! {
            _ = terminate.recv() => break,
            _ = interrupt.recv() => break,
            signal = lost.next() => {
                let Some(signal) = signal else { break };
                if signal.args().is_ok_and(|args| args.name() == NAME) {
                    eprintln!("xdg-desktop-portal-fluo: replaced by another backend");
                    break;
                }
            }
        }
    }
    Ok(())
}
