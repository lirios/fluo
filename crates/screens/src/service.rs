// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following the compositor, and doing what is asked.
//!
//! One thread owns the connection. It waits for the compositor, for what is
//! asked of the service, which comes on a channel with a descriptor to wake it
//! up, and for the time to confirm a setup to be over.

use std::{
    fmt::Display,
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback::{self, WlCallback},
        wl_output,
        wl_registry::WlRegistry,
    },
};
use wayland_protocols_wlr::output_management::v1::client::{
    zwlr_output_configuration_head_v1::ZwlrOutputConfigurationHeadV1,
    zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
};

use crate::{Mode, Screen, Setup, Transform, are_same};

/// How long there is to confirm a setup
pub const CONFIRM_TIME: Duration = Duration::from_secs(15);

/// How long going back to the setup before may take when the service ends
const QUIT_TIME: Duration = Duration::from_secs(3);

/// For what a monitor or the compositor does not say
const UNKNOWN: &str = "Unknown";

/// What changed
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Whether the compositor lets clients set the screens up. It comes after
    /// the first screens.
    Available(bool),
    /// The screens that are plugged in, the built-in ones first
    Screens(Vec<Screen>),
    /// Whether what was asked with [`Service::apply`] worked. The screens as
    /// they are then come before it.
    Applied(bool),
    /// The seconds left to [`keep`](Service::keep) the setup that was applied,
    /// or nothing when there is nothing to confirm anymore
    Confirm(Option<u32>),
}

enum Command {
    Apply(Vec<(String, Setup)>),
    Keep,
    Revert,
}

type Sink = dyn FnMut(Event) -> bool + Send;

/// Follows the compositor until it is dropped
pub struct Service {
    /// Taken to end the thread
    commands: Option<Sender<Command>>,
    wake: Option<Arc<OwnedFd>>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// Starts following the compositor of the environment.
    ///
    /// `sink` gets every change, from another thread, and returns whether it
    /// still wants them. Nothing is reported when there is no compositor.
    pub fn start(sink: impl FnMut(Event) -> bool + Send + 'static) -> Service {
        // The library that shows the user interface took WAYLAND_SOCKET, if
        // there was one, for itself
        let connect = || Connection::connect_to_env().map_err(|error| error.to_string());
        Service::spawn(connect, CONFIRM_TIME, Box::new(sink))
    }

    /// Starts following the compositor behind a socket, with another time to
    /// confirm a setup
    pub fn start_on(
        socket: UnixStream,
        confirm_time: Duration,
        sink: impl FnMut(Event) -> bool + Send + 'static,
    ) -> Service {
        let connect = || Connection::from_socket(socket).map_err(|error| error.to_string());
        Service::spawn(connect, confirm_time, Box::new(sink))
    }

    fn spawn(
        connect: impl FnOnce() -> Result<Connection, String> + Send + 'static,
        confirm_time: Duration,
        sink: Box<Sink>,
    ) -> Service {
        let (commands, receiver) = mpsc::channel();
        let start = || -> Result<_, std::io::Error> {
            let wake = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
            let woken = Arc::clone(&wake);
            let thread = thread::Builder::new()
                .name("fluo-screens".into())
                .spawn(move || match connect() {
                    Ok(connection) => run(&connection, &receiver, &woken, confirm_time, sink),
                    // As when the user interface is on X11
                    Err(error) => log(format_args!("no compositor to ask: {error}")),
                })?;
            Ok((wake, thread))
        };
        let (wake, thread) = start()
            .inspect_err(|error| log(format_args!("cannot start a thread: {error}")))
            .ok()
            .unzip();
        Service {
            commands: Some(commands),
            wake,
            thread,
        }
    }

    /// Sets the screens up, by their names. It does not wait: the result comes
    /// as an event, and when it worked, so does the time left to
    /// [`keep`](Service::keep) it.
    pub fn apply(&self, setups: Vec<(String, Setup)>) {
        self.send(Command::Apply(setups));
    }

    /// Confirms the setup that was applied
    pub fn keep(&self) {
        self.send(Command::Keep);
    }

    /// Goes back to the setup before the one that waits to be confirmed. That
    /// also happens when the time is over, and when the service is dropped.
    pub fn revert(&self) {
        self.send(Command::Revert);
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands
            && commands.send(command).is_ok()
        {
            self.wake_up();
        }
    }

    fn wake_up(&self) {
        if let Some(wake) = &self.wake {
            // It only fails when it was woken up already
            let _ = rustix::io::write(wake, &1u64.to_ne_bytes());
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.commands = None;
        self.wake_up();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn log(message: impl Display) {
    eprintln!("fluo-screens: {message}");
}

/// A screen as the compositor describes it, piece by piece
struct Head {
    resource: ZwlrOutputHeadV1,
    screen: Screen,
    modes: Vec<(ZwlrOutputModeV1, Mode)>,
    preferred: Option<ZwlrOutputModeV1>,
    current: Option<ZwlrOutputModeV1>,
}

impl Head {
    fn mode(&self, resource: &Option<ZwlrOutputModeV1>) -> Option<Mode> {
        let resource = resource.as_ref()?;
        let known = self.modes.iter().find(|(known, _)| known == resource);
        known.map(|(_, mode)| *mode)
    }

    fn screen(&self) -> Screen {
        let mut screen = self.screen.clone();
        screen.modes = self.modes.iter().map(|(_, mode)| *mode).collect();
        screen.preferred = self.mode(&self.preferred);
        screen.setup.mode = self.mode(&self.current);
        screen
    }
}

/// The screens and how they were set up, to go back to
type Before = Vec<Screen>;

/// A configuration that the compositor has not answered yet
struct Request {
    serial: u32,
    /// Nothing when it goes back itself
    before: Option<Before>,
}

/// A setup that has to be confirmed
struct Confirm {
    before: Before,
    deadline: Instant,
    /// The seconds left, as last reported
    reported: u32,
}

struct State {
    sink: Box<Sink>,
    listening: bool,
    confirm_time: Duration,
    manager: ZwlrOutputManagerV1,
    heads: Vec<Head>,
    /// The state of the heads that this is, once there is one
    serial: Option<u32>,
    /// The manager is gone
    finished: bool,
    screens: Vec<Screen>,
    request: Option<Request>,
    confirm: Option<Confirm>,
    /// What to go back to as soon as that is possible, and the state in which
    /// it was not
    back: Option<(Before, Option<u32>)>,
}

fn run(
    connection: &Connection,
    commands: &Receiver<Command>,
    wake: &OwnedFd,
    confirm_time: Duration,
    sink: Box<Sink>,
) {
    let (globals, mut queue) = match registry_queue_init::<State>(connection) {
        Ok(ready) => ready,
        Err(error) => return log(format_args!("cannot ask the compositor: {error}")),
    };
    // Other compositors do not all have it, which is fine
    let Ok(manager) = globals.bind(&queue.handle(), 1..=4, ()) else {
        return;
    };
    let mut state = State {
        sink,
        listening: true,
        confirm_time,
        manager,
        heads: Vec::new(),
        serial: None,
        finished: false,
        screens: Vec::new(),
        request: None,
        confirm: None,
        back: None,
    };
    if let Err(error) = follow(connection, &mut queue, &mut state, commands, wake) {
        log(format_args!("lost the compositor: {error}"));
    }
    state.report(Event::Confirm(None));
    state.report(Event::Available(false));
}

/// Goes on until the service is dropped, or the compositor is gone
fn follow(
    connection: &Connection,
    queue: &mut EventQueue<State>,
    state: &mut State,
    commands: &Receiver<Command>,
    wake: &OwnedFd,
) -> Result<(), Box<dyn std::error::Error>> {
    let handle = queue.handle();
    let mut quit: Option<Instant> = None;
    loop {
        queue.dispatch_pending(state)?;
        if state.finished {
            return Err("it stopped offering to set the screens up".into());
        }
        while quit.is_none() {
            match commands.try_recv() {
                Ok(command) => state.perform(&handle, command),
                Err(TryRecvError::Empty) if state.listening => break,
                // Nobody is left to confirm anything
                _ => {
                    quit = Some(Instant::now() + QUIT_TIME);
                }
            }
        }
        if quit.is_some() {
            state.go_back();
        }
        state.count_down(Instant::now());
        state.try_to_go_back(&handle);
        if let Some(quit) = quit
            && (!state.is_going_back() || Instant::now() >= quit)
        {
            // Whatever was asked last still has to get there
            let _ = connection.flush();
            return Ok(());
        }

        let blocked = match connection.flush() {
            Ok(()) => false,
            Err(wayland_client::backend::WaylandError::Io(error))
                if error.kind() == std::io::ErrorKind::WouldBlock =>
            {
                true
            }
            Err(error) => return Err(error.into()),
        };
        // There are events to dispatch otherwise
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let timeout = [quit, state.next_count()].into_iter().flatten().min();
        let timeout = timeout.map(|until| {
            let left = until.saturating_duration_since(Instant::now());
            // Rounded up, or it would wake up right before
            let left = left + Duration::from_millis(1);
            Timespec {
                tv_sec: left.as_secs() as i64,
                tv_nsec: left.subsec_nanos().into(),
            }
        });
        let mut events = PollFlags::IN;
        events.set(PollFlags::OUT, blocked);
        let readable = {
            let compositor = guard.connection_fd();
            let mut fds = [
                PollFd::new(&compositor, events),
                PollFd::new(wake, PollFlags::IN),
            ];
            match poll(&mut fds, timeout.as_ref()) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
            if fds[1].revents().contains(PollFlags::IN) {
                let _ = rustix::io::read(wake, &mut [0u8; 8]);
            }
            fds[0]
                .revents()
                .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
        };
        if readable {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl State {
    fn report(&mut self, event: Event) {
        if self.listening && !(self.sink)(event) {
            self.listening = false;
        }
    }

    fn perform(&mut self, handle: &QueueHandle<State>, command: Command) {
        match command {
            Command::Apply(setups) => {
                // One at a time, and not while it goes back
                let before = self.screens.clone();
                if self.request.is_none() && self.configure(handle, &setups, Some(before)) {
                    // Monitors that did not come back were waited for
                    self.back = None;
                } else {
                    self.report(Event::Applied(false));
                }
            }
            Command::Keep => {
                if self.confirm.take().is_some() {
                    self.report(Event::Confirm(None));
                }
            }
            Command::Revert => self.go_back(),
        }
    }

    /// Asks the compositor for a setup of the screens that are there now.
    /// Returns false when it is not for them.
    fn configure(
        &mut self,
        handle: &QueueHandle<State>,
        setups: &[(String, Setup)],
        before: Option<Before>,
    ) -> bool {
        let Some(serial) = self.serial else {
            return false;
        };
        let wanted: Option<Vec<_>> = self
            .heads
            .iter()
            .map(|head| {
                let mut setups = setups.iter();
                setups.find(|(name, _)| *name == head.screen.name)
            })
            .collect();
        let Some(wanted) = wanted.filter(|wanted| wanted.len() == setups.len()) else {
            return false;
        };
        let configuration = self.manager.create_configuration(serial, handle, ());
        for (head, (_, setup)) in self.heads.iter().zip(wanted) {
            if !setup.enabled {
                configuration.disable_head(&head.resource);
                continue;
            }
            let wanted = configuration.enable_head(&head.resource, handle, ());
            if let Some(mode) = setup.mode {
                match head.modes.iter().find(|(_, known)| *known == mode) {
                    Some((resource, _)) => wanted.set_mode(resource),
                    None => wanted.set_custom_mode(mode.width, mode.height, mode.refresh),
                }
            }
            if let Some((x, y)) = setup.position {
                wanted.set_position(x, y);
            }
            wanted.set_transform(to_wayland(setup.transform));
            wanted.set_scale(setup.scale);
        }
        configuration.apply();
        self.request = Some(Request { serial, before });
        true
    }

    /// Starts going back to the setup before the one to confirm
    fn go_back(&mut self) {
        if let Some(confirm) = self.confirm.take() {
            self.back = Some((confirm.before, None));
            self.report(Event::Confirm(None));
        }
    }

    /// Whether there is an answer to wait for before leaving
    fn is_going_back(&self) -> bool {
        let possible = |(before, _): &(Before, _)| are_same(before, &self.screens);
        self.request.is_some() || self.back.as_ref().is_some_and(possible)
    }

    /// Goes back once the compositor can. A monitor may be gone for a moment
    /// when its mode changes, and the setup is only for all of them.
    fn try_to_go_back(&mut self, handle: &QueueHandle<State>) {
        if self.request.is_some() {
            return;
        }
        let Some((before, tried)) = &self.back else {
            return;
        };
        if *tried == self.serial || !are_same(before, &self.screens) {
            return;
        }
        let before = before.clone();
        let setups: Vec<_> = before
            .iter()
            .map(|screen| (screen.name.clone(), screen.setup.clone()))
            .collect();
        self.back = Some((before, self.serial));
        self.configure(handle, &setups, None);
    }

    fn answered(&mut self, handle: &QueueHandle<State>, connection: &Connection, answer: Answer) {
        let Some(request) = self.request.take() else {
            return;
        };
        match (request.before, answer) {
            // The new state of the screens may come after the answer
            (Some(before), Answer::Succeeded) => {
                self.request = Some(Request {
                    serial: request.serial,
                    before: None,
                });
                connection.display().sync(handle, Followed(before));
            }
            (Some(_), _) => self.report(Event::Applied(false)),
            // It was made for a state that changed meanwhile, and is tried
            // again with the next one
            (None, Answer::Cancelled) => {}
            (None, Answer::Succeeded) => self.back = None,
            (None, Answer::Failed) => {
                log("the compositor could not go back to the setup before");
                self.back = None;
            }
        }
    }

    /// The setup that was asked for is there, and has to be confirmed.
    fn applied(&mut self, before: Before) {
        self.request = None;
        self.report(Event::Applied(true));
        // One that waits already was not confirmed either
        let before = self.confirm.take().map_or(before, |confirm| confirm.before);
        let reported = seconds(self.confirm_time);
        self.confirm = Some(Confirm {
            before,
            deadline: Instant::now() + self.confirm_time,
            reported,
        });
        self.report(Event::Confirm(Some(reported)));
    }

    /// When the seconds left change next
    fn next_count(&self) -> Option<Instant> {
        let confirm = self.confirm.as_ref()?;
        let after = Duration::from_secs(confirm.reported.saturating_sub(1).into());
        Some(
            confirm
                .deadline
                .checked_sub(after)
                .unwrap_or(confirm.deadline),
        )
    }

    fn count_down(&mut self, now: Instant) {
        let Some(confirm) = &mut self.confirm else {
            return;
        };
        let left = seconds(confirm.deadline.saturating_duration_since(now));
        if left == 0 {
            self.go_back();
        } else if left != confirm.reported {
            confirm.reported = left;
            self.report(Event::Confirm(Some(left)));
        }
    }

    /// Tells about the screens as they are described now.
    fn publish(&mut self, serial: u32) {
        let first = self.serial.is_none();
        self.serial = Some(serial);
        // The compositor may add one that is plugged in again at the end
        self.heads.sort_by_key(|head| {
            let screen = &head.screen;
            (!screen.is_built_in(), screen.name.clone())
        });
        let screens: Vec<_> = self.heads.iter().map(Head::screen).collect();
        if first || screens != self.screens {
            self.screens = screens.clone();
            self.report(Event::Screens(screens));
        }
        if first {
            self.report(Event::Available(true));
        }
    }

    fn head(&mut self, resource: &ZwlrOutputHeadV1) -> Option<&mut Head> {
        self.heads
            .iter_mut()
            .find(|head| head.resource == *resource)
    }
}

/// Seconds as people count them down: there is one left until there is none
fn seconds(left: Duration) -> u32 {
    left.as_millis().div_ceil(1000) as u32
}

fn to_wayland(transform: Transform) -> wl_output::Transform {
    use wl_output::Transform as Wayland;
    match transform {
        Transform::Normal => Wayland::Normal,
        Transform::Turned90 => Wayland::_90,
        Transform::Turned180 => Wayland::_180,
        Transform::Turned270 => Wayland::_270,
        Transform::Flipped => Wayland::Flipped,
        Transform::Flipped90 => Wayland::Flipped90,
        Transform::Flipped180 => Wayland::Flipped180,
        Transform::Flipped270 => Wayland::Flipped270,
    }
}

/// What a monitor does not say is empty
fn known(text: String) -> String {
    if text == UNKNOWN { String::new() } else { text }
}

#[derive(Clone, Copy)]
enum Answer {
    Succeeded,
    Failed,
    Cancelled,
}

/// The compositor told everything that a setup changed, and this is what was
/// there before
struct Followed(Before);

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrOutputManagerV1,
        event: zwlr_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_output_manager_v1::Event::Head { head } => state.heads.push(Head {
                resource: head,
                screen: Screen::default(),
                modes: Vec::new(),
                preferred: None,
                current: None,
            }),
            zwlr_output_manager_v1::Event::Done { serial } => state.publish(serial),
            zwlr_output_manager_v1::Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputManagerV1, [
        zwlr_output_manager_v1::EVT_HEAD_OPCODE => (ZwlrOutputHeadV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputHeadV1, ()> for State {
    fn event(
        state: &mut Self,
        resource: &ZwlrOutputHeadV1,
        event: zwlr_output_head_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_output_head_v1::Event;
        if let Event::Finished = event {
            state.heads.retain(|head| head.resource != *resource);
            if resource.version() >= zwlr_output_head_v1::REQ_RELEASE_SINCE {
                resource.release();
            }
            return;
        }
        let Some(head) = state.head(resource) else {
            return;
        };
        let screen = &mut head.screen;
        match event {
            Event::Name { name } => screen.name = name,
            Event::Description { description } => screen.description = description,
            Event::Make { make } => screen.make = known(make),
            Event::Model { model } => screen.model = known(model),
            Event::SerialNumber { serial_number } => screen.serial = known(serial_number),
            Event::Mode { mode } => {
                let nothing = Mode {
                    width: 0,
                    height: 0,
                    refresh: 0,
                };
                head.modes.push((mode, nothing));
            }
            Event::CurrentMode { mode } => head.current = Some(mode),
            Event::Enabled { enabled } => screen.setup.enabled = enabled != 0,
            Event::Position { x, y } => screen.setup.position = Some((x, y)),
            Event::Transform {
                transform: WEnum::Value(transform),
            } => {
                let transform = Transform::from_number(u32::from(transform) as i32);
                screen.setup.transform = transform.unwrap_or_default();
            }
            Event::Scale { scale } => screen.setup.scale = scale,
            _ => {}
        }
    }

    event_created_child!(State, ZwlrOutputHeadV1, [
        zwlr_output_head_v1::EVT_MODE_OPCODE => (ZwlrOutputModeV1, ()),
    ]);
}

impl Dispatch<ZwlrOutputModeV1, ()> for State {
    fn event(
        state: &mut Self,
        resource: &ZwlrOutputModeV1,
        event: zwlr_output_mode_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_output_mode_v1::Event;
        let head = state
            .heads
            .iter_mut()
            .find(|head| head.modes.iter().any(|(mode, _)| mode == resource));
        if let Event::Finished = event {
            if let Some(head) = head {
                head.modes.retain(|(mode, _)| mode != resource);
            }
            if resource.version() >= zwlr_output_mode_v1::REQ_RELEASE_SINCE {
                resource.release();
            }
            return;
        }
        let Some(head) = head else {
            return;
        };
        if let Event::Preferred = event {
            head.preferred = Some(resource.clone());
            return;
        }
        let Some((_, mode)) = head.modes.iter_mut().find(|(mode, _)| mode == resource) else {
            return;
        };
        match event {
            Event::Size { width, height } => (mode.width, mode.height) = (width, height),
            Event::Refresh { refresh } => mode.refresh = refresh,
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ()> for State {
    fn event(
        state: &mut Self,
        resource: &ZwlrOutputConfigurationV1,
        event: zwlr_output_configuration_v1::Event,
        _: &(),
        connection: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let answer = match event {
            zwlr_output_configuration_v1::Event::Succeeded => Answer::Succeeded,
            zwlr_output_configuration_v1::Event::Failed => Answer::Failed,
            zwlr_output_configuration_v1::Event::Cancelled => Answer::Cancelled,
            _ => return,
        };
        resource.destroy();
        state.answered(handle, connection, answer);
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrOutputConfigurationHeadV1,
        _: <ZwlrOutputConfigurationHeadV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCallback, Followed> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        Followed(before): &Followed,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.applied(before.clone());
        }
    }
}
