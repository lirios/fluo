// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{error::Error, ffi::OsString, io, os::fd::AsFd, sync::Arc, time::Instant};

use smithay::{
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode, PostAction, RegistrationToken,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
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

/// Wakes the loop when something is due for a user who stays away
#[derive(Default)]
struct IdleTimer(Option<(RegistrationToken, Instant)>);

impl IdleTimer {
    /// Sets the timer, unless it goes off early enough already
    fn arm<B: 'static>(&mut self, handle: &LoopHandle<'_, Runtime<B>>, aurora: &Aurora) {
        let Some(deadline) = aurora.idle.tracker.next_deadline() else {
            return;
        };
        // One that went off is gone from the loop
        let waiting = self.0.filter(|(_, at)| *at > Instant::now());
        if waiting.is_some_and(|(_, at)| at <= deadline) {
            return;
        }
        if let Some((token, _)) = waiting {
            handle.remove(token);
        }
        let timer = handle.insert_source(Timer::from_deadline(deadline), |_, _, runtime| {
            runtime.aurora.idle_tick(Instant::now());
            TimeoutAction::Drop
        });
        match timer {
            Ok(token) => self.0 = Some((token, deadline)),
            Err(error) => eprintln!("Could not wait for the user to stay away: {error}"),
        }
    }
}

/// Runs the compositor until it stops. `redraw` is called once at the start,
/// and then whenever something asked for a new frame; a backend may render
/// from it right away, or ask its windowing system for a frame. `fulfil` does
/// what the compositor asked of the backend since the last events.
pub(crate) fn run<B: 'static>(
    mut event_loop: EventLoop<Runtime<B>>,
    mut runtime: Runtime<B>,
    mut fulfil: impl FnMut(&mut Runtime<B>),
    mut redraw: impl FnMut(&mut Runtime<B>),
) -> Result<(), Box<dyn Error>> {
    redraw(&mut runtime);
    let signal = event_loop.get_signal();
    let handle = event_loop.handle();
    let mut idle = IdleTimer::default();
    idle.arm(&handle, &runtime.aurora);
    event_loop.run(None, &mut runtime, |runtime| {
        if runtime.aurora.quit {
            signal.stop();
        }
        runtime.aurora.update_idle_inhibition(Instant::now());
        runtime.aurora.remove_retired_globals(Instant::now());
        fulfil(runtime);
        runtime.aurora.sync_output_management();
        if std::mem::take(&mut runtime.redraw) {
            redraw(runtime);
        }
        if let Err(error) = runtime.display.flush_clients()
            && error.kind() != io::ErrorKind::WouldBlock
        {
            runtime.error.get_or_insert_with(|| Box::new(error));
            signal.stop();
        }
        idle.arm(&handle, &runtime.aurora);
    })?;

    runtime.error.map_or(Ok(()), Err)
}
