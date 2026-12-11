// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{error::Error, time::Instant};

use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    desktop::layer_map_for_output,
    input::pointer::{CursorIcon, CursorImageStatus},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{calloop::EventLoop, wayland_server::Display},
    utils::{IsAlive, Transform},
};

use crate::{
    handlers::dmabuf,
    ready::Ready,
    runtime::{self, Runtime},
    shell,
    state::Aurora,
};

type GraphicsBackend = WinitGraphicsBackend<GlesRenderer>;

pub(crate) fn run(mut ready: Ready) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<Runtime<GraphicsBackend>>::try_new()?;
    let display = Display::new()?;
    let display_handle = display.handle();
    let mut aurora = Aurora::new(&display_handle)?;
    let (mut backend, events) = winit::init::<GlesRenderer>()?;
    backend.window().set_title("Fluo");
    let render_node = dmabuf::render_node(backend.renderer());
    aurora.create_dmabuf_global(backend.renderer(), render_node);
    let output = Output::new(
        "Fluo-1".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Liri".into(),
            model: "Fluo nested output".into(),
        },
    );
    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    output.create_global::<Aurora>(&display_handle);
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    aurora.space.map_output(&output, (0, 0));

    let socket_name = runtime::register_wayland(&event_loop, &display)?;
    let runtime = Runtime::new(backend, display, aurora);
    let handle = event_loop.handle();

    let start = Instant::now();
    let signal = event_loop.get_signal();
    let mut damage = OutputDamageTracker::from_output(&output);
    handle.insert_source(events, move |event, _, runtime| match event {
        WinitEvent::Resized { size, .. } if size.w > 0 && size.h > 0 => {
            let mode = Mode {
                size,
                refresh: 60_000,
            };
            output.change_current_state(Some(mode), None, None, None);
            output.set_preferred(mode);
            layer_map_for_output(&output).arrange();
            runtime.aurora.rearrange_windows();
            runtime.aurora.configure_lock_surface();
            runtime.redraw = true;
        }
        WinitEvent::Input(event) => {
            runtime.aurora.process_input(event);
            runtime.redraw = true;
        }
        WinitEvent::Focus(false) => {
            runtime
                .aurora
                .release_all_keys(start.elapsed().as_millis() as u32);
            runtime.redraw = true;
        }
        WinitEvent::Redraw if runtime.error.is_none() => {
            if let Err(error) = render(&output, &mut damage, runtime, start) {
                runtime.error = Some(error);
                signal.stop();
            }
        }
        WinitEvent::CloseRequested => signal.stop(),
        _ => {}
    })?;

    println!(
        "Fluo listening on WAYLAND_DISPLAY={}",
        socket_name.to_string_lossy()
    );
    ready.notify(&socket_name);
    shell::supervise(
        &handle,
        display_handle,
        socket_name,
        |runtime: &mut Runtime<GraphicsBackend>| runtime.aurora.is_locked(),
    )?;
    runtime::run(event_loop, runtime, |runtime| {
        runtime.aurora.import_dmabufs(runtime.backend.renderer());
        runtime.backend.window().request_redraw()
    })
}

fn render(
    output: &Output,
    damage: &mut OutputDamageTracker,
    runtime: &mut Runtime<GraphicsBackend>,
    start: Instant,
) -> Result<(), Box<dyn Error>> {
    let backend = &mut runtime.backend;
    let size = backend.window_size();
    if size.w == 0 || size.h == 0 {
        // Nothing of the session can be seen
        runtime.aurora.confirm_lock();
        return Ok(());
    }

    let state = &mut runtime.aurora;
    state.space.refresh();
    state.popups.cleanup();
    state.refresh_pointer_focus(start.elapsed().as_millis() as u32);
    {
        let (renderer, mut framebuffer) = backend.bind()?;
        let elements = state.output_elements(renderer, output);
        damage.render_output(
            renderer,
            &mut framebuffer,
            0,
            &elements,
            state.clear_color(),
        )?;
    }
    backend.submit(None)?;
    state.confirm_lock();
    update_cursor(backend, state);
    state.send_frames(output, start.elapsed());
    // Nothing else may ask for the next frame of an animation
    runtime.redraw |= state.is_animating();
    Ok(())
}

/// Show named cursors with the host's cursor. Cursor surfaces are drawn by Fluo.
fn update_cursor(backend: &GraphicsBackend, state: &Aurora) {
    let icon = match (state.pointer.cursor, &state.cursor_status) {
        (Some(icon), _) => Some(icon),
        (None, CursorImageStatus::Named(icon)) => Some(*icon),
        (None, CursorImageStatus::Surface(surface)) if !surface.alive() => {
            Some(CursorIcon::Default)
        }
        (None, CursorImageStatus::Surface(_) | CursorImageStatus::Hidden) => None,
    };
    let window = backend.window();
    window.set_cursor_visible(icon.is_some());
    if let Some(icon) = icon {
        window.set_cursor(icon);
    }
}
