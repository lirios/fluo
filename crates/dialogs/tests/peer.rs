// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The portal's proxy against the shell's service, over a peer-to-peer
//! connection.

use std::{os::unix::net::UnixStream, thread, time::Duration};

use async_channel::Receiver;
use fluo_dialogs::{
    AccessRequest, Answer, Choice, DENIED, DialogsProxy, ENDED, Event, GRANTED, Service,
};
use zbus::{Connection, connection};

struct Shell {
    service: Service,
    events: Receiver<Event>,
}

impl Shell {
    async fn next(&self) -> Event {
        tokio::time::timeout(Duration::from_secs(5), self.events.recv())
            .await
            .expect("nothing happened")
            .unwrap()
    }

    async fn shown(&self) -> (u32, AccessRequest) {
        match self.next().await {
            Event::Access { ticket, request } => (ticket, request),
            other => panic!("{other:?}"),
        }
    }
}

async fn start() -> (Shell, DialogsProxy<'static>) {
    let (server, client) = UnixStream::pair().unwrap();
    let (sender, events) = async_channel::unbounded();
    // Each side waits for the other to greet it
    let server = thread::spawn(move || {
        let builder = connection::Builder::async_io_unix_stream(server)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p();
        Service::serve_peer(builder, move |event| {
            let _ = sender.try_send(event);
        })
    });
    let client: Connection = zbus::block_on(
        connection::Builder::async_io_unix_stream(client)
            .p2p()
            .build(),
    )
    .unwrap();
    let service = server.join().unwrap().unwrap();
    let shell = Shell { service, events };
    assert_eq!(shell.next().await, Event::Serving);
    (shell, DialogsProxy::new(&client).await.unwrap())
}

fn ask(
    portal: &DialogsProxy<'static>,
    id: u32,
    request: AccessRequest,
) -> tokio::task::JoinHandle<zbus::Result<Answer>> {
    let portal = portal.clone();
    tokio::spawn(async move { portal.access_dialog(id, &request).await })
}

fn camera() -> AccessRequest {
    AccessRequest {
        app_id: "org.example.App".into(),
        kind: String::new(),
        subject: String::new(),
        image: String::new(),
        title: "Use the camera?".into(),
        subtitle: "<b>App</b> wants to use the camera".into(),
        body: "You can change this later.".into(),
        deny_label: "Deny".into(),
        grant_label: "Allow".into(),
        icon: "camera-web-symbolic".into(),
        choices: vec![Choice {
            id: "remember".into(),
            label: "Remember".into(),
            options: Vec::new(),
            selected: "true".into(),
        }],
    }
}

#[tokio::test]
async fn carries_the_question_and_the_answer() {
    let (shell, portal) = start().await;

    let call = ask(&portal, 1, camera());
    let (ticket, request) = shell.shown().await;
    assert_eq!(request, camera());
    shell.service.grant(ticket, &["false".into()]);
    assert_eq!(
        call.await.unwrap().unwrap(),
        (GRANTED, vec![("remember".into(), "false".into())])
    );

    let call = ask(&portal, 2, camera());
    let (ticket, _) = shell.shown().await;
    shell.service.deny(ticket);
    assert_eq!(call.await.unwrap().unwrap(), (DENIED, Vec::new()));
}

#[tokio::test]
async fn closing_ends_the_call_and_the_dialog() {
    let (shell, portal) = start().await;
    let call = ask(&portal, 1, camera());
    let (ticket, _) = shell.shown().await;

    portal.close(1).await.unwrap();
    assert_eq!(call.await.unwrap().unwrap(), (ENDED, Vec::new()));
    assert_eq!(shell.next().await, Event::Closed { ticket });
}

#[tokio::test]
async fn a_shell_that_goes_away_fails_the_call() {
    let (shell, portal) = start().await;
    let call = ask(&portal, 1, camera());
    shell.shown().await;

    drop(shell.service);
    let answer = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("the call is still pending")
        .unwrap();
    assert!(answer.is_err(), "{answer:?}");
}
