// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Both sides on a private bus, and what happens when either leaves.

#[path = "../../logind/tests/common/mod.rs"]
mod common;

use std::time::Duration;

use async_channel::Receiver;
use common::Bus;
use fluo_screen_labels::{NAME, Request, ScreenLabelsProxy, Service};
use tempfile::TempDir;
use zbus::Connection;

/// None when dbus-daemon is not installed, and the test is skipped
fn bus() -> Option<(TempDir, Bus)> {
    let dir = tempfile::tempdir().unwrap();
    let Some(bus) = Bus::start(dir.path()) else {
        eprintln!("Skipped: dbus-daemon is not installed");
        return None;
    };
    Some((dir, bus))
}

/// A shell, and whether the labels are wanted whenever that changes
fn shell(bus: &Bus) -> (Service, Receiver<bool>) {
    let (sender, wanted) = async_channel::unbounded();
    let builder = zbus::connection::Builder::address(bus.address.as_str()).unwrap();
    let service = Service::start_on(builder, move |wanted| {
        let _ = sender.try_send(wanted);
    })
    .unwrap();
    (service, wanted)
}

async fn program(bus: &Bus) -> (Connection, ScreenLabelsProxy<'static>) {
    let connection = bus.connect().await;
    let labels = ScreenLabelsProxy::new(&connection).await.unwrap();
    (connection, labels)
}

async fn next(wanted: &Receiver<bool>) -> bool {
    tokio::time::timeout(Duration::from_secs(5), wanted.recv())
        .await
        .expect("nothing happened")
        .unwrap()
}

async fn nothing_happens(wanted: &Receiver<bool>) {
    let waited = tokio::time::timeout(Duration::from_millis(300), wanted.recv()).await;
    assert!(waited.is_err(), "{waited:?}");
}

#[tokio::test]
async fn the_labels_are_shown_while_someone_wants_them() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, wanted) = shell(&bus);
    let (_one, one) = program(&bus).await;
    let (_other, other) = program(&bus).await;

    one.show().await.unwrap();
    assert!(next(&wanted).await);
    // Asking twice is asking once
    one.show().await.unwrap();
    other.show().await.unwrap();
    one.hide().await.unwrap();
    assert!(wanted.is_empty());
    other.hide().await.unwrap();
    assert!(!next(&wanted).await);
    // Nothing to hide
    other.hide().await.unwrap();
    assert!(wanted.is_empty());
}

#[tokio::test]
async fn a_program_that_leaves_does_not_want_them_anymore() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, wanted) = shell(&bus);
    let (connection, labels) = program(&bus).await;
    labels.show().await.unwrap();
    assert!(next(&wanted).await);

    drop(labels);
    connection.close().await.unwrap();
    assert!(!next(&wanted).await);
}

#[tokio::test]
async fn a_request_shows_them_until_it_is_dropped() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, wanted) = shell(&bus);
    let request = Request::start_on(&bus.address);
    request.set_active(false);
    nothing_happens(&wanted).await;

    request.set_active(true);
    assert!(next(&wanted).await);
    request.set_active(false);
    assert!(!next(&wanted).await);
    request.set_active(true);
    assert!(next(&wanted).await);
    drop(request);
    assert!(!next(&wanted).await);
}

#[tokio::test]
async fn the_last_of_many_changes_counts() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    for last in [true, false] {
        let (_service, wanted) = shell(&bus);
        let request = Request::start_on(&bus.address);
        for _ in 0..50 {
            request.set_active(!last);
            request.set_active(last);
        }
        let mut now = false;
        while let Ok(change) = tokio::time::timeout(Duration::from_millis(500), wanted.recv()).await
        {
            now = change.unwrap();
        }
        assert_eq!(now, last);
    }
}

#[tokio::test]
async fn a_shell_that_comes_later_is_asked_too() {
    let Some((_dir, bus)) = bus() else {
        return;
    };
    let request = Request::start_on(&bus.address);
    request.set_active(true);
    // Let it find that there is no shell
    tokio::time::sleep(Duration::from_millis(300)).await;

    let (service, wanted) = shell(&bus);
    assert!(next(&wanted).await);

    // Another one waits in line for the name, as when the shell is reloaded
    let (second, second_wanted) = shell(&bus);
    nothing_happens(&second_wanted).await;
    drop(service);
    assert!(next(&second_wanted).await);

    // One that starts when the labels are not wanted anymore is left alone
    drop(second);
    request.set_active(false);
    let (_third, third_wanted) = shell(&bus);
    nothing_happens(&third_wanted).await;
    request.set_active(true);
    assert!(next(&third_wanted).await);
}

#[tokio::test]
async fn nobody_takes_the_name_from_a_running_shell() {
    use zbus::fdo::{RequestNameFlags, RequestNameReply};

    let Some((_dir, bus)) = bus() else {
        return;
    };
    let (_service, _wanted) = shell(&bus);
    let stranger = bus.connect().await;
    let reply = stranger
        .request_name_with_flags(NAME, RequestNameFlags::ReplaceExisting.into())
        .await
        .unwrap();
    assert_eq!(reply, RequestNameReply::InQueue);
}
