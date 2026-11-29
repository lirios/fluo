// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{error::Error, time::Instant};

use smithay::{
    backend::{
        renderer::{
            damage::OutputDamageTracker, element::surface::WaylandSurfaceRenderElement,
            gles::GlesRenderer,
        },
        winit::{self, WinitEvent, WinitGraphicsBackend},
    },
    desktop::layer_map_for_output,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{calloop::EventLoop, wayland_server::Display},
    utils::Transform,
};

use crate::{
    runtime::{self, Runtime},
    shell,
    state::Aurora,
};

type GraphicsBackend = WinitGraphicsBackend<GlesRenderer>;

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<Runtime<GraphicsBackend>>::try_new()?;
    let display = Display::new()?;
    let display_handle = display.handle();
    let mut aurora = Aurora::new(&display_handle)?;
    let (backend, events) = winit::init::<GlesRenderer>()?;
    backend.window().set_title("Fluo");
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
            runtime.redraw = true;
        }
        WinitEvent::Input(event) => {
            runtime.aurora.process_input(event);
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
    shell::supervise(&handle, display_handle, socket_name)?;
    runtime::run(event_loop, runtime, |backend| {
        backend.window().request_redraw()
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
        return Ok(());
    }

    let state = &mut runtime.aurora;
    state.space.refresh();
    state.popups.cleanup();
    {
        let (renderer, mut framebuffer) = backend.bind()?;
        smithay::desktop::space::render_output::<_, WaylandSurfaceRenderElement<GlesRenderer>, _, _>(
            output,
            renderer,
            &mut framebuffer,
            1.0,
            0,
            [&state.space],
            &[],
            damage,
            [0.08, 0.09, 0.13, 1.0],
        )?;
    }
    backend.submit(None)?;

    for window in state.space.elements() {
        window.send_frame(output, start.elapsed(), None, |_, _| Some(output.clone()));
    }
    for layer in layer_map_for_output(output).layers() {
        layer.send_frame(output, start.elapsed(), None, |_, _| Some(output.clone()));
    }
    Ok(())
}
