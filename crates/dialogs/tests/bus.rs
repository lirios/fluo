// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service on a private bus: who may call it, and what happens when either
//! side leaves.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::{path::PathBuf, time::Duration};

use async_channel::Receiver;
use common::Bus;
use fluo_dialogs::{
    AccessRequest, Answer, DialogsProxy, ENDED, Event, GRANTED, NAME, PORTAL_NAME, Service,
};
use tempfile::TempDir;
use zbus::{
    Connection,
    fdo::{DBusProxy, RequestNameFlags, RequestNameReply},
    names::{BusName, OwnedUniqueName},
    proxy::CacheProperties,
};

fn builder(bus: &Bus) -> zbus::connection::Builder<'_> {
    zbus::connection::Builder::address(bus.address.as_str()).unwrap()
}

async fn connect(bus: &Bus) -> Connection {
    builder(bus).build().await.unwrap()
}

/// None when dbus-daemon is not installed, and the test is skipped
fn bus() -> Option<(TempDir, Bus)> {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return None;
    };
    Some((dir, bus))
}

/// A shell that takes this test for the portal's program
async fn shell(bus: &Bus) -> (Service, Receiver<Event>) {
    shell_for(bus, std::env::current_exe().unwrap()).await
}

async fn shell_for(bus: &Bus, program: PathBuf) -> (Service, Receiver<Event>) {
    let (sender, events) = async_channel::unbounded();
    let service = Service::start_on(builder(bus), program, move |event| {
        let _ = sender.try_send(event);
    })
    .unwrap();
    assert_eq!(next(&events).await, Event::Serving);
    (service, events)
}

async fn next(events: &Receiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .expect("nothing happened")
        .unwrap()
}

async fn shown(events: &Receiver<Event>) -> u32 {
    match next(events).await {
        Event::Access { ticket, .. } => ticket,
        other => panic!("{other:?}"),
    }
}

async fn proxy(connection: &Connection) -> DialogsProxy<'static> {
    DialogsProxy::builder(connection)
        .cache_properties(CacheProperties::No)
        .build()
        .await
        .unwrap()
}

async fn portal(bus: &Bus) -> (Connection, DialogsProxy<'static>) {
    let connection = connect(bus).await;
    connection.request_name(PORTAL_NAME).await.unwrap();
    let dialogs = proxy(&connection).await;
    (connection, dialogs)
}

fn ask(portal: &DialogsProxy<'static>, id: u32) -> tokio::task::JoinHandle<zbus::Result<Answer>> {
    let portal = portal.clone();
    tokio::spawn(async move { portal.access_dialog(id, &AccessRequest::default()).await })
}

async fn finished<T>(task: tokio::task::JoinHandle<T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the call is still pending")
        .unwrap()
}

fn error_name(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(name, _, _) => name.to_string(),
        other => other.to_string(),
    }
}

#[tokio::test]
async fn only_the_portal_may_call() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (service, events) = shell(&bus).await;
    let stranger = proxy(&connect(&bus).await).await;
    let denied = "org.freedesktop.DBus.Error.AccessDenied";

    // Nobody owns the portal's name yet
    let error = finished(ask(&stranger, 1)).await.unwrap_err();
    assert_eq!(error_name(error), denied);

    let (_portal, portal) = portal(&bus).await;
    let error = finished(ask(&stranger, 2)).await.unwrap_err();
    assert_eq!(error_name(error), denied);
    assert_eq!(error_name(stranger.close(1).await.unwrap_err()), denied);
    assert!(events.is_empty());

    let call = ask(&portal, 1);
    service.grant(shown(&events).await, &[]);
    assert_eq!(finished(call).await.unwrap(), (GRANTED, Vec::new()));
}

async fn owner(dbus: &DBusProxy<'_>) -> OwnedUniqueName {
    dbus.get_name_owner(BusName::try_from(NAME).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn nobody_takes_the_name_from_a_running_shell() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, _events) = shell(&bus).await;
    let other = connect(&bus).await;
    let dbus = DBusProxy::new(&other).await.unwrap();
    let shell_name = owner(&dbus).await;

    let reply = other
        .request_name_with_flags(
            NAME,
            RequestNameFlags::ReplaceExisting | RequestNameFlags::DoNotQueue,
        )
        .await;
    assert!(
        matches!(
            reply,
            Err(zbus::Error::NameTaken) | Ok(RequestNameReply::Exists)
        ),
        "{reply:?}"
    );
    assert_eq!(owner(&dbus).await, shell_name);
}

#[test]
fn only_a_peer_is_taken_to_be_the_portal() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    // On a bus anyone can call, so who does has to be checked
    assert!(Service::serve_peer(builder(&bus), |_| {}).is_err());
}

#[tokio::test]
async fn the_name_is_not_enough_without_the_portal_program() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    // Another program than this one, and one that is not there
    for program in ["/bin/sh", "/nowhere"] {
        let (_service, events) = shell_for(&bus, program.into()).await;
        let (connection, portal) = portal(&bus).await;

        let error = finished(ask(&portal, 1)).await.unwrap_err();
        assert_eq!(error_name(error), "org.freedesktop.DBus.Error.AccessDenied");
        assert!(events.is_empty());
        connection.close().await.unwrap();
    }
}

#[tokio::test]
async fn a_portal_that_leaves_takes_its_dialogs_with_it() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, events) = shell(&bus).await;
    let (connection, portal) = portal(&bus).await;
    let call = ask(&portal, 1);
    let ticket = shown(&events).await;

    connection.release_name(PORTAL_NAME).await.unwrap();
    assert_eq!(next(&events).await, Event::Closed { ticket });
    assert_eq!(finished(call).await.unwrap(), (ENDED, Vec::new()));
}

#[tokio::test]
async fn a_shell_that_goes_away_fails_the_call_and_the_next_one_takes_over() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_connection, portal) = portal(&bus).await;
    // Without a shell there is nobody to call
    let error = finished(ask(&portal, 1)).await.unwrap_err();
    assert_eq!(
        error_name(error),
        "org.freedesktop.DBus.Error.ServiceUnknown"
    );

    let (old, old_events) = shell(&bus).await;
    let call = ask(&portal, 2);
    shown(&old_events).await;
    // As on a reload, the new one starts before the old one is gone, and waits
    // for the name
    let dbus = DBusProxy::new(&connect(&bus).await).await.unwrap();
    let old_name = owner(&dbus).await;
    let (new, new_events) = shell(&bus).await;
    assert_eq!(owner(&dbus).await, old_name);
    drop(old);
    assert_eq!(
        error_name(finished(call).await.unwrap_err()),
        "org.freedesktop.DBus.Error.NoReply"
    );

    for _ in 0..250 {
        let name = BusName::try_from(NAME).unwrap();
        if dbus.name_has_owner(name).await.unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let call = ask(&portal, 3);
    new.grant(shown(&new_events).await, &[]);
    assert_eq!(finished(call).await.unwrap(), (GRANTED, Vec::new()));
}
