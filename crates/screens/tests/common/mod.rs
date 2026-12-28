// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A compositor that has nothing but screens to set up.

// Each test uses only some of it
#![allow(dead_code)]

use std::{
    collections::VecDeque,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use wayland_protocols_wlr::output_management::v1::server::{
    zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource, WEnum, backend::ClientData, protocol::wl_output::Transform,
};

/// Width, height and refresh rate
type Mode = (i32, i32, i32);

/// A screen, as it is set up
#[derive(Clone, Debug, PartialEq)]
pub struct FakeScreen {
    pub name: String,
    pub model: String,
    /// The first one is the preferred one
    pub modes: Vec<Mode>,
    pub enabled: bool,
    pub mode: Mode,
    pub position: (i32, i32),
    pub transform: u32,
    pub scale: f64,
}

impl FakeScreen {
    pub fn new(name: &str, model: &str, modes: &[Mode], x: i32) -> Self {
        Self {
            name: name.into(),
            model: model.into(),
            modes: modes.to_vec(),
            enabled: true,
            mode: modes[0],
            position: (x, 0),
            transform: 0,
            scale: 1.0,
        }
    }
}

/// A laptop with a monitor on its right
pub fn laptop_and_monitor() -> Vec<FakeScreen> {
    let panel = [(1920, 1200, 60_000), (1280, 800, 60_000)];
    let monitor = [(2560, 1440, 59_951), (1920, 1080, 60_000)];
    vec![
        FakeScreen::new("DP-1", "Desk monitor", &monitor, 1920),
        FakeScreen::new("eDP-1", "Panel", &panel, 0),
    ]
}

/// What to answer to a setup, instead of doing it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Succeed,
    Fail,
    /// As when something changed meanwhile
    Cancel,
}

struct Head {
    name: String,
    resource: ZwlrOutputHeadV1,
    modes: Vec<(Mode, ZwlrOutputModeV1)>,
}

#[derive(Default)]
struct State {
    screens: Vec<FakeScreen>,
    managers: Vec<(ZwlrOutputManagerV1, Vec<Head>)>,
    serial: u32,
    answers: VecDeque<Answer>,
    /// How many setups were asked for
    asked: usize,
}

pub struct Compositor {
    state: Arc<Mutex<State>>,
    display: DisplayHandle,
    socket: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct Nobody;
impl ClientData for Nobody {}

impl Compositor {
    /// Listens on `socket`. Clients can set the screens up, unless there are
    /// none at all.
    pub fn start(socket: &Path, screens: Vec<FakeScreen>) -> Compositor {
        let mut display = Display::<State>::new().unwrap();
        let mut handle = display.handle();
        if !screens.is_empty() {
            handle.create_global::<State, ZwlrOutputManagerV1, ()>(4, ());
        }
        let listener = ListeningSocket::bind_absolute(socket.to_owned()).unwrap();
        let state = Arc::new(Mutex::new(State {
            screens,
            serial: 1,
            ..State::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let mut compositor = Compositor {
            state: Arc::clone(&state),
            display: display.handle(),
            socket: socket.to_owned(),
            stop: Arc::clone(&stop),
            thread: None,
        };
        compositor.thread = Some(thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if let Some(client) = listener.accept().unwrap() {
                    handle.insert_client(client, Arc::new(Nobody)).unwrap();
                }
                display
                    .dispatch_clients(&mut state.lock().unwrap())
                    .unwrap();
                display.flush_clients().unwrap();
                thread::sleep(Duration::from_millis(2));
            }
        }));
        compositor
    }

    pub fn connect(&self) -> UnixStream {
        UnixStream::connect(&self.socket).unwrap()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// How a screen is set up
    pub fn screen(&self, name: &str) -> FakeScreen {
        let state = self.state();
        let mut screens = state.screens.iter();
        screens.find(|screen| screen.name == name).unwrap().clone()
    }

    pub fn screens(&self) -> Vec<FakeScreen> {
        self.state().screens.clone()
    }

    /// How many setups were asked for so far
    pub fn asked(&self) -> usize {
        self.state().asked
    }

    /// What to answer to the next setups. They succeed otherwise.
    pub fn answer(&self, answers: &[Answer]) {
        self.state().answers.extend(answers);
    }

    pub fn unplug(&self, name: &str) -> FakeScreen {
        let mut state = self.state();
        let index = state.screens.iter().position(|screen| screen.name == name);
        let screen = state.screens.remove(index.unwrap());
        for (_, heads) in &mut state.managers {
            let index = heads.iter().position(|head| head.name == name).unwrap();
            let head = heads.remove(index);
            for (_, mode) in head.modes {
                mode.finished();
            }
            head.resource.finished();
        }
        state.done();
        screen
    }

    pub fn plug(&self, screen: FakeScreen) {
        let mut state = self.state();
        for (manager, heads) in &mut state.managers {
            heads.push(announce(&self.display, manager, &screen));
        }
        state.screens.push(screen);
        state.done();
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn announce(display: &DisplayHandle, manager: &ZwlrOutputManagerV1, screen: &FakeScreen) -> Head {
    let client = manager.client().unwrap();
    let head = client
        .create_resource::<ZwlrOutputHeadV1, String, State>(display, 4, screen.name.clone())
        .unwrap();
    manager.head(&head);
    head.name(screen.name.clone());
    head.description(format!("Liri {}", screen.model));
    head.make("Liri".into());
    head.model(screen.model.clone());
    let mut announced = Head {
        name: screen.name.clone(),
        resource: head,
        modes: Vec::new(),
    };
    for mode in &screen.modes {
        announced.add_mode(display, *mode, screen.modes[0] == *mode);
    }
    announced.describe(display, screen);
    announced
}

impl Head {
    fn add_mode(&mut self, display: &DisplayHandle, mode: Mode, preferred: bool) {
        let client = self.resource.client().unwrap();
        let resource = client
            .create_resource::<ZwlrOutputModeV1, Mode, State>(display, 3, mode)
            .unwrap();
        self.resource.mode(&resource);
        resource.size(mode.0, mode.1);
        resource.refresh(mode.2);
        if preferred {
            resource.preferred();
        }
        self.modes.push((mode, resource));
    }

    /// Tells how it is set up, of which only a part is told when it is off
    fn describe(&mut self, display: &DisplayHandle, screen: &FakeScreen) {
        self.resource.enabled(screen.enabled.into());
        if !screen.enabled {
            return;
        }
        if !self.modes.iter().any(|(mode, _)| *mode == screen.mode) {
            self.add_mode(display, screen.mode, false);
        }
        let mode = self.modes.iter().find(|(mode, _)| *mode == screen.mode);
        self.resource.current_mode(&mode.unwrap().1);
        self.resource.position(screen.position.0, screen.position.1);
        self.resource
            .transform(Transform::try_from(screen.transform).unwrap());
        self.resource.scale(screen.scale);
    }
}

impl State {
    /// Everything about the screens was told
    fn done(&mut self) {
        self.serial += 1;
        for (manager, _) in &self.managers {
            manager.done(self.serial);
        }
    }
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for State {
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrOutputManagerV1>,
        _: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        let manager = data_init.init(resource, ());
        let announce = |screen| announce(display, &manager, screen);
        let heads = state.screens.iter().map(announce).collect();
        manager.done(state.serial);
        state.managers.push((manager, heads));
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        if let zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } = request {
            data_init.init(id, Configuration(serial, Mutex::default()));
        }
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        resource: &ZwlrOutputManagerV1,
        _: &(),
    ) {
        state.managers.retain(|(manager, _)| manager != resource);
    }
}

impl Dispatch<ZwlrOutputHeadV1, String> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: zwlr_output_head_v1::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputModeV1, Mode> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: zwlr_output_mode_v1::Request,
        _: &Mode,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

/// The state it was made for, and the changes to the screens by name
struct Configuration(u32, Mutex<Vec<(String, Vec<Change>)>>);

enum Change {
    Enabled(bool),
    Mode(Mode),
    Position(i32, i32),
    Transform(u32),
    Scale(f64),
}

impl Dispatch<ZwlrOutputConfigurationV1, Configuration> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        data: &Configuration,
        display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_v1::{Error, Request};
        let name = |head: &ZwlrOutputHeadV1| head.data::<String>().unwrap().clone();
        let mut heads = data.1.lock().unwrap();
        match request {
            Request::EnableHead { id, head } => {
                let name = name(&head);
                data_init.init(id, (resource.clone(), name.clone()));
                heads.push((name, vec![Change::Enabled(true)]));
            }
            Request::DisableHead { head } => {
                heads.push((name(&head), vec![Change::Enabled(false)]));
            }
            Request::Apply => {
                state.asked += 1;
                let answer = state.answers.pop_front().unwrap_or(Answer::Succeed);
                if data.0 != state.serial || answer == Answer::Cancel {
                    resource.cancelled();
                    state.done();
                    return;
                }
                if heads.len() != state.screens.len() {
                    resource.post_error(Error::UnconfiguredHead, "a head was left out");
                    return;
                }
                if answer == Answer::Fail {
                    resource.failed();
                    return;
                }
                for (name, changes) in heads.drain(..) {
                    let mut screens = state.screens.iter_mut();
                    let screen = screens.find(|screen| screen.name == name).unwrap();
                    for change in changes {
                        match change {
                            Change::Enabled(enabled) => screen.enabled = enabled,
                            Change::Mode(mode) => screen.mode = mode,
                            Change::Position(x, y) => screen.position = (x, y),
                            Change::Transform(transform) => screen.transform = transform,
                            Change::Scale(scale) => screen.scale = scale,
                        }
                    }
                }
                // Before the screens change for clients, as Fluo does
                resource.succeeded();
                for (_, heads) in &mut state.managers {
                    for head in heads {
                        let mut screens = state.screens.iter();
                        let screen = screens.find(|screen| screen.name == head.name);
                        head.describe(display, screen.unwrap());
                    }
                }
                state.done();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, (ZwlrOutputConfigurationV1, String)> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        (configuration, name): &(ZwlrOutputConfigurationV1, String),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_head_v1::Request;
        let change = match request {
            Request::SetMode { mode } => Change::Mode(*mode.data::<Mode>().unwrap()),
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => Change::Mode((width, height, refresh)),
            Request::SetPosition { x, y } => Change::Position(x, y),
            Request::SetTransform {
                transform: WEnum::Value(transform),
            } => Change::Transform(transform.into()),
            Request::SetScale { scale } => Change::Scale(scale),
            _ => return,
        };
        let configuration = configuration.data::<Configuration>().unwrap();
        let mut heads = configuration.1.lock().unwrap();
        let head = heads.iter_mut().find(|(other, _)| other == name).unwrap();
        head.1.push(change);
    }
}
