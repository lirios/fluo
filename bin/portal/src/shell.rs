// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The shell's dialog service, as the interfaces that show dialogs use it.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use fluo_dialogs::DialogsProxy;
use zbus::{
    Connection, ObjectServer, message::Header, proxy::CacheProperties, zvariant::ObjectPath,
};

use crate::{portal::Error, request};

/// Shared by the interfaces, so that no two requests get the same ID
#[derive(Clone)]
pub(crate) struct Shell {
    dialogs: DialogsProxy<'static>,
    last_id: Arc<AtomicU32>,
}

impl Shell {
    pub(crate) async fn new(connection: &Connection) -> zbus::Result<Self> {
        let dialogs = DialogsProxy::builder(connection)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        Ok(Self {
            dialogs,
            last_id: Arc::default(),
        })
    }

    pub(crate) fn dialogs(&self) -> &DialogsProxy<'static> {
        &self.dialogs
    }

    /// Names a request to the shell, never twice
    pub(crate) fn next_id(&self) -> u32 {
        self.last_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Waits for `asked`, the call that shows the dialog of the request `id`,
    /// while the request at `handle` is wanted. None when it ended without an
    /// answer: it was closed, or the shell did not ask.
    pub(crate) async fn ask<T>(
        &self,
        connection: &Connection,
        server: &ObjectServer,
        header: &Header<'_>,
        handle: &ObjectPath<'_>,
        id: u32,
        asked: impl Future<Output = zbus::Result<T>>,
    ) -> Result<Option<T>, Error> {
        let caller = header
            .sender()
            .ok_or_else(|| Error::Failed("the caller has no name".into()))?
            .to_owned();
        match request::while_open(connection, server, handle, caller, asked).await? {
            Some(Ok(answer)) => Ok(Some(answer)),
            Some(Err(error)) => {
                eprintln!("The shell did not ask the user: {error}");
                Ok(None)
            }
            None => {
                // Without a shell there is nothing to take down
                let _ = self.dialogs.close(id).await;
                Ok(None)
            }
        }
    }
}
