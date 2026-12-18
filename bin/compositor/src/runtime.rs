// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{error::Error, ffi::OsString, io, os::fd::AsFd, sync::Arc};

use smithay::{
    reexports::{
        calloop::{EventLoop, Interest, Mode, PostAction, generic::Generic},
        wayland_server::Display,
    },
    wayland::socket::ListeningSocketSource,
};

use crate::{handlers::ClientState, state::Aurora};

pub(crate) struct Runtime<B> {
    pub(crate) backend: B,
    pub(crate) aurora: Aurora,
    pub(crate) redraw: bool,
    pub(crate) error: Option<Box<dyn Error>>,
    display: Display<Aurora>,
}

impl<B> Runtime<B> {
    pub(crate) fn new(backend: B, display: Display<Aurora>, aurora: Aurora) -> Self {
        Self {
            backend,
            aurora,
            redraw: false,
            error: None,
            display,
        }
    }
}

/// Ends the compositor from outside its backend, with the error that made it
pub(crate) fn stop<B>(runtime: &mut Runtime<B>, error: Option<Box<dyn Error>>) {
    runtime.aurora.quit = true;
    if let Some(error) = error {
        runtime.error.get_or_insert(error);
    }
}

pub(crate) fn register_wayland<B: 'static>(
    event_loop: &EventLoop<Runtime<B>>,
    display: &Display<Aurora>,
) -> Result<OsString, Box<dyn Error>> {
    let mut display_handle = display.handle();
    let listener = ListeningSocketSource::new_auto()?;
    let socket_name = listener.socket_name().to_os_string();
    let handle = event_loop.handle();
    handle.insert_source(listener, move |stream, _, _| {
        if let Err(error) = display_handle.insert_client(stream, Arc::new(ClientState::default())) {
            eprintln!("Could not accept Wayland client: {error}");
        }
    })?;

    // Poll a duplicate of the display FD so dispatch can borrow the owned display mutably
    let display_fd = display.as_fd().try_clone_to_owned()?;
    handle.insert_source(
        Generic::new(display_fd, Interest::READ, Mode::Level),
        |_, _, runtime| {
            runtime.display.dispatch_clients(&mut runtime.aurora)?;
            runtime.redraw = true;
            Ok(PostAction::Continue)
        },
    )?;

    Ok(socket_name)
}

/// Runs the compositor until it stops. `redraw` is called once at the start,
/// and then whenever something asked for a new frame; a backend may render
/// from it right away, or ask its windowing system for a frame.
pub(crate) fn run<B: 'static>(
    mut event_loop: EventLoop<Runtime<B>>,
    mut runtime: Runtime<B>,
    mut redraw: impl FnMut(&mut Runtime<B>),
) -> Result<(), Box<dyn Error>> {
    redraw(&mut runtime);
    let signal = event_loop.get_signal();
    event_loop.run(None, &mut runtime, |runtime| {
        if runtime.aurora.quit {
            signal.stop();
        }
        if std::mem::take(&mut runtime.redraw) {
            redraw(runtime);
        }
        if let Err(error) = runtime.display.flush_clients()
            && error.kind() != io::ErrorKind::WouldBlock
        {
            runtime.error.get_or_insert_with(|| Box::new(error));
            signal.stop();
        }
    })?;

    runtime.error.map_or(Ok(()), Err)
}
