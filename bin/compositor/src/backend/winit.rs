// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backend inside another desktop: each screen is a window. A file can
//! describe the screens to simulate: see docs/architecture/outputs.md.

mod events;
mod screens;
mod window;

use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use smithay::{
    output::{Mode, Output},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode as PollMode, PostAction, generic::Generic,
        },
        wayland_server::Display,
        winit::{
            dpi::LogicalSize,
            window::{Window, WindowAttributes, WindowId},
        },
    },
    utils::Scale,
};

use self::{
    events::{Change, Event, Requests, Source},
    screens::FakeScreen,
    window::Canvas,
};
use crate::{
    edid::Monitor,
    handlers::{ScreenBackend, dmabuf},
    input::Positions,
    keybindings,
    outputs::{Screen, ScreenState, output_scale},
    peripherals,
    ready::Ready,
    runtime::{self, Runtime},
    shell::{self, Role},
    state::Aurora,
};

/// The only screen, without a file
const DEFAULT_NAME: &str = "Fluo-1";
const DEFAULT_SIZE: (i32, i32) = (1280, 800);
const REFRESH: i32 = 60_000;

/// The window of a screen.
struct Shown {
    output: Output,
    canvas: Canvas,
}

struct Nested {
    // Before the renderer that draws on them
    windows: Vec<Shown>,
    renderer: smithay::backend::renderer::gles::GlesRenderer,
    requests: Requests,
    /// The screens whose window was asked for, and is not there yet
    waiting: Vec<String>,
    /// What the file says, or nothing without one
    config: Option<Vec<FakeScreen>>,
    start: Instant,
}

/// Whether there is still something to show
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    GoOn,
    /// The last window was closed
    Done,
}

pub(crate) fn run(
    mut ready: Ready,
    role: Role,
    file: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let config = file.as_deref().map(screens::load).transpose()?;
    let event_loop = EventLoop::<Runtime<Nested>>::try_new()?;
    let display = Display::new()?;
    let display_handle = display.handle();
    let mut aurora = Aurora::new(&display_handle)?;
    let requests = Requests::default();
    let mut source = Source::new(requests.clone())?;
    let renderer = window::renderer(source.display())?;
    let render_node = dmabuf::render_node(&renderer);
    aurora.create_dmabuf_global(&renderer, render_node);

    let mut nested = Nested {
        windows: Vec::new(),
        renderer,
        requests,
        waiting: Vec::new(),
        config: None,
        start: Instant::now(),
    };
    match config {
        Some(config) => nested.configure(&mut aurora, config),
        None => nested.add_default_screen(&mut aurora),
    }
    // Before clients come, so that they see the size of the windows
    let (events, _) = source.dispatch();
    for event in events {
        if let Event::Created { name, window } = event {
            nested.created(&mut aurora, &name, window?)?;
        }
    }

    let socket_name = runtime::register_wayland(&event_loop, &display)?;
    keybindings::watch(&event_loop.handle(), &mut aurora);
    peripherals::watch_keyboard(&event_loop.handle(), &mut aurora);
    let runtime = Runtime::new(nested, display, aurora);
    let handle = event_loop.handle();

    let signal = event_loop.get_signal();
    handle.insert_source(source, move |event, _, runtime| {
        let Runtime {
            backend: nested,
            aurora,
            ..
        } = runtime;
        match nested.handle(aurora, event) {
            Ok((outcome, redraw)) => {
                runtime.redraw |= redraw;
                if outcome == Outcome::Done {
                    signal.stop();
                }
            }
            Err(error) => {
                runtime.error.get_or_insert(error);
                signal.stop();
            }
        }
    })?;
    if let Some(file) = file {
        watch(&handle, file);
    }

    println!(
        "Fluo listening on WAYLAND_DISPLAY={}",
        socket_name.to_string_lossy()
    );
    ready.notify(&socket_name);
    shell::supervise(
        &handle,
        display_handle,
        socket_name,
        role,
        |runtime: &mut Runtime<Nested>| runtime.aurora.is_locked(),
        runtime::stop,
    )?;
    runtime::run(
        event_loop,
        runtime,
        // The host desktop blanks, locks and suspends
        |runtime| {
            runtime.aurora.backend_requests.clear();
            runtime.aurora.fulfil_screen_requests(&mut runtime.backend);
        },
        redraw,
    )
}

/// Follows the file that describes the screens.
fn watch(handle: &LoopHandle<'static, Runtime<Nested>>, file: PathBuf) {
    let failed = |error: &dyn std::fmt::Display| {
        eprintln!("Changes to {} will not be noticed: {error}", file.display());
    };
    let fd = match screens::watch(&file) {
        Ok(fd) => fd,
        Err(error) => return failed(&error),
    };
    let path = file.clone();
    let source = Generic::new(fd, Interest::READ, PollMode::Level);
    let inserted = handle.insert_source(source, move |_, fd, runtime| {
        if screens::has_changed(fd, &path)? {
            reload(runtime, &path);
        }
        Ok(PostAction::Continue)
    });
    if let Err(error) = inserted {
        failed(&error);
    }
}

fn reload(runtime: &mut Runtime<Nested>, path: &Path) {
    match screens::load(path) {
        Ok(config) => {
            runtime.backend.configure(&mut runtime.aurora, config);
            runtime.redraw = true;
        }
        Err(error) => eprintln!("Keeping the screens as they are: {error}"),
    }
}

/// Asks the host when to draw.
fn redraw(runtime: &mut Runtime<Nested>) {
    let Runtime {
        backend: nested,
        aurora,
        ..
    } = runtime;
    aurora.import_dmabufs(&mut nested.renderer);
    // The host may never ask to draw a window that it does not show, and the
    // lock waits for all of them
    if aurora.is_lock_pending() {
        for index in 0..nested.windows.len() {
            if let Err(error) = nested.render(aurora, index) {
                eprintln!("Could not draw the lock screen: {error}");
            }
        }
    }
    for shown in &nested.windows {
        shown.canvas.window().request_redraw();
    }
}

impl ScreenBackend for Nested {
    fn test_screens(&self, _: &Aurora, _: &[ScreenState]) -> Result<(), String> {
        // A window can have any size
        Ok(())
    }

    fn follow_screens(&mut self, aurora: &mut Aurora) -> Result<(), String> {
        aurora.layout_screens();
        self.sync_windows(aurora);
        Ok(())
    }
}

impl Nested {
    fn add_default_screen(&mut self, aurora: &mut Aurora) {
        let monitor = Monitor {
            make: Some("Liri".into()),
            model: Some("Fluo nested output".into()),
            ..Default::default()
        };
        let output = monitor.output(DEFAULT_NAME.into());
        let mode = Mode {
            size: DEFAULT_SIZE.into(),
            refresh: REFRESH,
        };
        output.set_preferred(mode);
        output.change_current_state(Some(mode), None, None, None);
        aurora.screens.insert(0, Screen::new(output, None));
        aurora.layout_screens();
        self.sync_windows(aurora);
    }

    /// Makes the screens those of the file. One that is as it was in the file
    /// is left as it is now.
    fn configure(&mut self, aurora: &mut Aurora, config: Vec<FakeScreen>) {
        let old = self.config.replace(config.clone()).unwrap_or_default();
        // What the file says now wins over what clients set before
        let edited = old.iter().any(|screen| {
            config
                .iter()
                .any(|new| new.name == screen.name && new != screen)
        });
        if edited {
            aurora.setups.forget();
        }
        let mut unplugged = false;
        for screen in &old {
            let same = config.iter().any(|new| new.is_same_monitor(screen));
            if !same && aurora.screens.find(&screen.name).is_some() {
                println!("Unplugging {}", screen.name);
                aurora.screens.remove(&aurora.display, &screen.name);
                unplugged = true;
            }
        }
        let mut plugged_in = Vec::new();
        for (index, screen) in config.iter().enumerate() {
            let name = &screen.name;
            let output = match aurora.screens.find(name) {
                Some(_) if old.contains(screen) => continue,
                Some(plugged) => plugged.output.clone(),
                None => {
                    println!("Plugging in {name}");
                    plugged_in.push(name.clone());
                    let output = screen.monitor.output(name.clone());
                    let serial = screen.monitor.serial.clone();
                    aurora
                        .screens
                        .insert(index, Screen::new(output.clone(), serial));
                    output
                }
            };
            for mode in output.modes() {
                if !screen.modes.contains(&mode) {
                    output.delete_mode(mode);
                }
            }
            for mode in &screen.modes {
                output.add_mode(*mode);
            }
            output.set_preferred(screen.modes[0]);
            output.change_current_state(
                Some(screen.modes[0]),
                Some(screen.transform),
                Some(output_scale(screen.scale)),
                None,
            );
            if let Some(plugged) = aurora.screens.find_mut(name) {
                plugged.position = screen.position;
                plugged.enabled = true;
            }
        }
        let names: Vec<_> = config.iter().map(|screen| screen.name.as_str()).collect();
        aurora.screens.sort_by_names(&names);
        if unplugged || !plugged_in.is_empty() {
            aurora.recall_setup(&plugged_in);
        }
        aurora.layout_screens();
        self.sync_windows(aurora);
    }

    /// Opens, closes and resizes windows, so that each screen that is on has
    /// one of its size.
    fn sync_windows(&mut self, aurora: &Aurora) {
        let is_on = |output: &Output| aurora.output_geometry(output).is_some();
        if self.windows.iter().any(|shown| !is_on(&shown.output)) {
            // The context may be using what goes away
            if let Err(error) = self.renderer.egl_context().unbind() {
                eprintln!("Could not let go of a window: {error}");
            }
            self.windows.retain(|shown| is_on(&shown.output));
        }
        self.waiting.retain(|name| {
            let wanted = aurora
                .screens
                .find(name)
                .is_some_and(|screen| is_on(&screen.output));
            if !wanted {
                self.requests.cancel(name);
            }
            wanted
        });
        for screen in aurora.screens.iter().filter(|screen| screen.enabled) {
            let name = screen.output.name();
            let Some(size) = self.wanted_size(&screen.output) else {
                continue;
            };
            if let Some(shown) = self
                .windows
                .iter()
                .find(|shown| shown.output == screen.output)
            {
                let window = shown.canvas.window();
                let current = window.inner_size().to_logical::<f64>(window.scale_factor());
                if (current.width - size.width).abs() >= 1.0
                    || (current.height - size.height).abs() >= 1.0
                {
                    let _ = window.request_inner_size(size);
                }
            } else if !self.waiting.contains(&name) {
                let attributes = self.window_attributes(&screen.output, size);
                self.waiting.push(name.clone());
                self.requests.window(name, attributes);
            }
        }
    }

    /// What the file says about a screen
    fn fake(&self, output: &Output) -> Option<&FakeScreen> {
        let name = output.name();
        self.config.iter().flatten().find(|fake| fake.name == name)
    }

    /// The size of the window that shows an output upright, in the host's
    /// logical pixels.
    fn wanted_size(&self, output: &Output) -> Option<LogicalSize<f64>> {
        let size = output
            .current_transform()
            .transform_size(output.current_mode()?.size)
            .to_f64()
            .upscale(self.fake(output).map_or(1.0, |fake| fake.zoom));
        Some(LogicalSize::new(size.w.max(1.0), size.h.max(1.0)))
    }

    fn window_attributes(&self, output: &Output, size: LogicalSize<f64>) -> WindowAttributes {
        let title = match self.fake(output) {
            Some(fake) => {
                let monitor = [&fake.monitor.make, &fake.monitor.model];
                let monitor: Vec<_> = monitor.into_iter().flatten().cloned().collect();
                if monitor.is_empty() {
                    format!("{} – Fluo", fake.name)
                } else {
                    format!("{} ({}) – Fluo", fake.name, monitor.join(" "))
                }
            }
            None => "Fluo".into(),
        };
        Window::default_attributes()
            .with_title(title)
            .with_inner_size(size)
            // A screen keeps its mode when its window is resized
            .with_resizable(self.fake(output).is_none())
    }

    /// A window that was asked for is there.
    fn created(
        &mut self,
        aurora: &mut Aurora,
        name: &str,
        window: Arc<Window>,
    ) -> Result<(), Box<dyn Error>> {
        self.waiting.retain(|other| other != name);
        let Some(screen) = aurora.screens.find(name) else {
            return Ok(());
        };
        let output = screen.output.clone();
        if aurora.output_geometry(&output).is_none() {
            // Turned off meanwhile
            return Ok(());
        }
        let canvas = Canvas::new(&mut self.renderer, window)?;
        self.windows.push(Shown { output, canvas });
        self.resized(aurora, self.windows.len() - 1);
        Ok(())
    }

    /// Without a file, the screen has the size of its window.
    fn resized(&mut self, aurora: &mut Aurora, index: usize) {
        let shown = &self.windows[index];
        let size = shown.canvas.size();
        if self.config.is_some() || size.w == 0 || size.h == 0 {
            return;
        }
        let output = &shown.output;
        let mode = Mode {
            size: output.current_transform().transform_size(size),
            refresh: REFRESH,
        };
        if output.current_mode() == Some(mode) {
            return;
        }
        for old in output.modes() {
            output.delete_mode(old);
        }
        output.set_preferred(mode);
        output.change_current_state(Some(mode), None, None, None);
        aurora.layout_screens();
    }

    fn index_of(&self, id: WindowId) -> Option<usize> {
        self.windows
            .iter()
            .position(|shown| shown.canvas.window().id() == id)
    }

    /// Says whether to go on, and whether to draw everything again.
    fn handle(
        &mut self,
        aurora: &mut Aurora,
        event: Event,
    ) -> Result<(Outcome, bool), Box<dyn Error>> {
        let (id, change) = match event {
            Event::Created { name, window } => {
                self.created(aurora, &name, window?)?;
                return Ok((Outcome::GoOn, true));
            }
            Event::Changed(id, change) => (id, change),
        };
        // The last events of a window that is gone
        let Some(index) = self.index_of(id) else {
            return Ok((Outcome::GoOn, false));
        };
        match change {
            Change::Resized => self.resized(aurora, index),
            Change::Input(event) => {
                let output = self.windows[index].output.clone();
                aurora.process_input(event, Some(Positions::Upright(&output)));
                // The host desktop keeps its consoles and backlight
                aurora.backend_requests.clear();
            }
            Change::Unfocused => {
                aurora.release_all_keys(self.start.elapsed().as_millis() as u32);
            }
            Change::Redraw => {
                let animating = self.render(aurora, index)?;
                return Ok((Outcome::GoOn, animating));
            }
            Change::CloseRequested => {
                let name = self.windows[index].output.name();
                println!("Unplugging {name}");
                aurora.screens.remove(&aurora.display, &name);
                aurora.recall_setup(&[]);
                aurora.layout_screens();
                self.sync_windows(aurora);
                if self.windows.is_empty() && self.waiting.is_empty() {
                    return Ok((Outcome::Done, false));
                }
            }
        }
        Ok((Outcome::GoOn, true))
    }

    /// Draws a window, and says whether it needs another frame, which nothing
    /// else may ask for.
    fn render(&mut self, aurora: &mut Aurora, index: usize) -> Result<bool, Box<dyn Error>> {
        let Shown { output, canvas } = &mut self.windows[index];
        let size = canvas.size();
        let logical = aurora
            .output_geometry(output)
            .map(|geometry| geometry.size)
            .unwrap_or_default();
        if size.w == 0 || size.h == 0 || logical.w == 0 || logical.h == 0 {
            // Nothing of the session can be seen
            aurora.confirm_lock_on(output);
            return Ok(false);
        }
        let time = self.start.elapsed();
        aurora.refresh_desktop(time);
        let shown = output
            .current_mode()
            .map(|mode| output.current_transform().transform_size(mode.size));
        // The window may be smaller than the screen, or have the size that the
        // host wants
        let scale = if shown == Some(size) {
            Scale::from(output.current_scale().fractional_scale())
        } else {
            Scale::from((
                f64::from(size.w) / f64::from(logical.w),
                f64::from(size.h) / f64::from(logical.h),
            ))
        };
        let elements = aurora.output_elements(&mut self.renderer, output, scale);
        canvas.draw(&mut self.renderer, scale, aurora.clear_color(), &elements)?;
        aurora.confirm_lock_on(output);
        update_cursor(canvas.window(), aurora);
        aurora.send_frames(output, time);
        Ok(aurora.is_animating())
    }
}

/// Show named cursors with the host's cursor. Cursor surfaces are drawn by Fluo.
fn update_cursor(window: &Window, aurora: &Aurora) {
    let icon = aurora.named_cursor();
    window.set_cursor_visible(icon.is_some());
    if let Some(icon) = icon {
        window.set_cursor(icon);
    }
}
