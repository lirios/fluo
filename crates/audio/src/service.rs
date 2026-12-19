// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Following the sound server, and doing what is asked.
//!
//! One thread owns the connection and everything that was read from it. What is
//! asked of the service and what libpulse calls back with arrive on the same
//! channel. libpulse runs a threaded mainloop, whose callbacks only send, and
//! whose lock the thread of the service holds to make requests.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use libpulse_binding::{
    context::{Context, FlagSet, State},
    mainloop::threaded::Mainloop,
    proplist::{Proplist, properties},
    volume::Volume,
};

use crate::{
    Card, Device, Stream,
    apps::Apps,
    client::{self, List, Reply},
    state::{self, RawDevice, RawStream, Snapshot},
};

/// How long to wait before connecting to a server again
const RETRY: Duration = Duration::from_secs(2);

/// The list that a volume or a mute belongs to
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Output,
    Input,
    Playback,
    Recording,
}

/// What changed, as the new state
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Whether a server answers. It comes after the first lists of one that
    /// started to, and after the lists were emptied when it stopped.
    Available(bool),
    Outputs(Vec<Device>),
    Inputs(Vec<Device>),
    Playback(Vec<Stream>),
    Recording(Vec<Stream>),
    Cards(Vec<Card>),
}

enum Command {
    DefaultOutput(String),
    DefaultInput(String),
    Volume(Kind, u32, f64),
    Muted(Kind, u32, bool),
    CardProfile(u32, String),
}

enum Input {
    Command(Command),
    /// The state of the connection changed
    Connection,
    Changed(List),
    Reply(Reply),
    Quit,
}

type Sink = dyn Fn(Event) -> bool + Send;

/// Follows the sound server until it is dropped
pub struct Service {
    inputs: Sender<Input>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// Starts following the server of the environment.
    ///
    /// `sink` gets every change, from another thread, and returns whether it
    /// still wants them. Nothing is reported until a server answers.
    pub fn start(sink: impl Fn(Event) -> bool + Send + 'static) -> Service {
        Service::spawn(None, Box::new(sink))
    }

    /// Starts following the server at an address, such as
    /// `unix:/run/user/1000/pulse/native`
    pub fn start_on(
        server: impl Into<String>,
        sink: impl Fn(Event) -> bool + Send + 'static,
    ) -> Service {
        Service::spawn(Some(server.into()), Box::new(sink))
    }

    fn spawn(server: Option<String>, sink: Box<Sink>) -> Service {
        let (inputs, receiver) = mpsc::channel();
        let sender = inputs.clone();
        let thread = thread::Builder::new()
            .name("fluo-audio".into())
            .spawn(move || Worker::new(sender, sink).run(server.as_deref(), &receiver))
            .inspect_err(|error| eprintln!("fluo-audio: cannot start a thread: {error}"))
            .ok();
        Service { inputs, thread }
    }

    /// Makes an output the default one. Like the other requests, it does not
    /// wait, the change comes as an event, and it returns false when the
    /// service is not running. Without a server it does nothing.
    pub fn set_default_output(&self, name: impl Into<String>) -> bool {
        self.send(Command::DefaultOutput(name.into()))
    }

    pub fn set_default_input(&self, name: impl Into<String>) -> bool {
        self.send(Command::DefaultInput(name.into()))
    }

    /// Sets the volume of the loudest channel, where 1 is 100% and at most
    /// [`MAX_VOLUME`](crate::MAX_VOLUME), keeping the balance
    pub fn set_volume(&self, kind: Kind, index: u32, volume: f64) -> bool {
        self.send(Command::Volume(kind, index, volume))
    }

    pub fn set_muted(&self, kind: Kind, index: u32, muted: bool) -> bool {
        self.send(Command::Muted(kind, index, muted))
    }

    pub fn set_card_profile(&self, index: u32, profile: impl Into<String>) -> bool {
        self.send(Command::CardProfile(index, profile.into()))
    }

    fn send(&self, command: Command) -> bool {
        self.thread.is_some() && self.inputs.send(Input::Command(command)).is_ok()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // The callbacks hold senders too, so the channel does not close by itself
        let _ = self.inputs.send(Input::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How a connection ended
enum Ended {
    Quit,
    Lost,
}

/// Whether a list is being read, and whether it must be read again after
#[derive(Clone, Copy, Default)]
struct Pending {
    reading: bool,
    stale: bool,
    read_once: bool,
}

/// What the sink was last told
#[derive(Default)]
struct Published {
    available: bool,
    outputs: Vec<Device>,
    inputs: Vec<Device>,
    playback: Vec<Stream>,
    recording: Vec<Stream>,
    cards: Vec<Card>,
}

struct Worker {
    sender: Sender<Input>,
    sink: Box<Sink>,
    /// Whether the sink still wants events
    listening: bool,
    published: Published,
    snapshot: Snapshot,
    pending: [Pending; List::ALL.len()],
    apps: Apps,
}

/// Runs `f` with the lock of the mainloop held, which libpulse asks of
/// everything that touches its objects
fn locked<R>(mainloop: &mut Mainloop, f: impl FnOnce() -> R) -> R {
    mainloop.lock();
    let result = f();
    mainloop.unlock();
    result
}

impl Worker {
    fn new(sender: Sender<Input>, sink: Box<Sink>) -> Worker {
        Worker {
            sender,
            sink,
            listening: true,
            published: Published::default(),
            snapshot: Snapshot::default(),
            pending: Default::default(),
            apps: Apps::from_environment(),
        }
    }

    fn run(mut self, server: Option<&str>, receiver: &Receiver<Input>) {
        let Some(mut mainloop) = Mainloop::new() else {
            eprintln!("fluo-audio: cannot create a mainloop");
            return;
        };
        if let Err(error) = mainloop.start() {
            eprintln!("fluo-audio: cannot start the mainloop: {error}");
            return;
        }
        while let Ended::Lost = self.connection(&mut mainloop, server, receiver) {
            self.forget();
            if let Ended::Quit = wait(receiver, RETRY) {
                break;
            }
        }
        mainloop.stop();
    }

    /// One connection to the server, until it is lost or there is no more to do
    fn connection(
        &mut self,
        mainloop: &mut Mainloop,
        server: Option<&str>,
        receiver: &Receiver<Input>,
    ) -> Ended {
        mainloop.lock();
        let context = self.connect(mainloop, server);
        mainloop.unlock();
        let Some(mut context) = context else {
            return Ended::Lost;
        };

        let mut ready = false;
        let ended = loop {
            let Ok(input) = receiver.recv() else {
                break Ended::Quit;
            };
            let state = locked(mainloop, || self.handle(&mut context, &mut ready, input));
            if let Some(ended) = state {
                break ended;
            }
            if !self.listening {
                break Ended::Quit;
            }
        };

        locked(mainloop, || {
            context.set_state_callback(None);
            context.set_subscribe_callback(None);
            context.disconnect();
            drop(context);
        });
        ended
    }

    fn connect(&self, mainloop: &Mainloop, server: Option<&str>) -> Option<Context> {
        let mut proplist = Proplist::new()?;
        for (key, value) in [
            (properties::APPLICATION_ID, "io.liri.Fluo.Settings"),
            (properties::APPLICATION_NAME, "Fluo Settings"),
            (properties::APPLICATION_ICON_NAME, "preferences-system"),
        ] {
            // Only invalid keys fail
            let _ = proplist.set_str(key, value);
        }
        let mut context = Context::new_with_proplist(mainloop, "Fluo Settings", &proplist)?;
        let sender = self.sender.clone();
        context.set_state_callback(Some(Box::new(move || {
            let _ = sender.send(Input::Connection);
        })));
        // A settings page must not start a sound server
        context
            .connect(server, FlagSet::NOAUTOSPAWN, None)
            .ok()
            .map(|()| context)
    }

    /// Handles an input with the lock held, and says whether to leave
    fn handle(&mut self, context: &mut Context, ready: &mut bool, input: Input) -> Option<Ended> {
        match input {
            Input::Quit => return Some(Ended::Quit),
            Input::Connection => match context.get_state() {
                State::Ready if !*ready => {
                    *ready = true;
                    self.follow(context);
                }
                State::Failed | State::Terminated => return Some(Ended::Lost),
                _ => {}
            },
            // Anything else needs a server, and may be left over from the last one
            _ if !*ready || context.get_state() != State::Ready => {}
            Input::Changed(list) => self.read(context, list),
            Input::Reply(reply) => self.apply(context, reply),
            Input::Command(command) => self.perform(context, command),
        }
        None
    }

    /// Subscribes to the changes, then reads everything
    fn follow(&mut self, context: &mut Context) {
        let sender = self.sender.clone();
        context.set_subscribe_callback(Some(Box::new(move |facility, _, _| {
            if let Some(list) = facility.and_then(List::of) {
                let _ = sender.send(Input::Changed(list));
            }
        })));
        context.subscribe(List::interests(), |success| {
            if !success {
                eprintln!("fluo-audio: cannot follow the changes of the server");
            }
        });
        for list in List::ALL {
            self.read(context, list);
        }
    }

    /// Reads a list, or remembers to when the one being read arrives
    fn read(&mut self, context: &Context, list: List) {
        let pending = &mut self.pending[list as usize];
        if pending.reading {
            pending.stale = true;
            return;
        }
        pending.reading = true;
        let sender = self.sender.clone();
        client::read(context, list, move |reply| {
            let _ = sender.send(Input::Reply(reply));
        });
    }

    fn apply(&mut self, context: &Context, reply: Reply) {
        let list = match reply {
            Reply::Server {
                default_sink,
                default_source,
            } => {
                self.snapshot.default_sink = default_sink;
                self.snapshot.default_source = default_source;
                List::Server
            }
            Reply::Sinks(sinks) => {
                self.snapshot.sinks = sinks;
                List::Sinks
            }
            Reply::Sources(sources) => {
                self.snapshot.sources = sources;
                List::Sources
            }
            Reply::SinkInputs(streams) => {
                self.snapshot.sink_inputs = streams;
                List::SinkInputs
            }
            Reply::SourceOutputs(streams) => {
                self.snapshot.source_outputs = streams;
                List::SourceOutputs
            }
            Reply::Cards(cards) => {
                self.snapshot.cards = cards;
                List::Cards
            }
            Reply::Clients(clients) => {
                self.snapshot.clients = clients.into_iter().collect();
                List::Clients
            }
            Reply::Failed(list) => {
                eprintln!("fluo-audio: cannot read {list:?} from the server");
                list
            }
        };
        let pending = &mut self.pending[list as usize];
        pending.reading = false;
        pending.read_once = true;
        if std::mem::take(&mut pending.stale) {
            self.read(context, list);
        }
        if self.pending.iter().all(|pending| pending.read_once) {
            self.publish();
        }
    }

    fn perform(&mut self, context: &mut Context, command: Command) {
        // Only what the server listed is asked for
        match command {
            Command::DefaultOutput(name) => {
                if self.snapshot.sinks.iter().any(|sink| sink.name == name) {
                    context.set_default_sink(&name, report("set the default output"));
                }
            }
            Command::DefaultInput(name) => {
                if self
                    .snapshot
                    .sources
                    .iter()
                    .any(|source| source.name == name)
                {
                    context.set_default_source(&name, report("set the default input"));
                }
            }
            Command::Volume(kind, index, volume) => {
                self.set_volume(context, kind, index, volume);
            }
            Command::Muted(kind, index, muted) => {
                if self.channels(kind, index).is_none() {
                    return;
                }
                let mut introspect = context.introspect();
                let done = Some(Box::new(report("mute")) as Box<dyn FnMut(bool)>);
                match kind {
                    Kind::Output => introspect.set_sink_mute_by_index(index, muted, done),
                    Kind::Input => introspect.set_source_mute_by_index(index, muted, done),
                    Kind::Playback => introspect.set_sink_input_mute(index, muted, done),
                    Kind::Recording => introspect.set_source_output_mute(index, muted, done),
                };
            }
            Command::CardProfile(index, profile) => {
                let offered = self.snapshot.cards.iter().any(|card| {
                    card.index == index && card.profiles.iter().any(|p| p.name == profile)
                });
                if offered {
                    context.introspect().set_card_profile_by_index(
                        index,
                        &profile,
                        Some(Box::new(report("set the card profile"))),
                    );
                }
            }
        }
    }

    fn set_volume(&mut self, context: &Context, kind: Kind, index: u32, volume: f64) {
        let Some(loudest) = state::raw_volume(volume) else {
            return;
        };
        let Some(channels) = self.channels(kind, index) else {
            return;
        };
        let mut volumes = client::channel_volumes(channels);
        if volumes.scale(Volume(loudest)).is_none() {
            return;
        }
        let mut introspect = context.introspect();
        let done = Some(Box::new(report("set the volume")) as Box<dyn FnMut(bool)>);
        match kind {
            Kind::Output => introspect.set_sink_volume_by_index(index, &volumes, done),
            Kind::Input => introspect.set_source_volume_by_index(index, &volumes, done),
            Kind::Playback => introspect.set_sink_input_volume(index, &volumes, done),
            Kind::Recording => introspect.set_source_output_volume(index, &volumes, done),
        };
    }

    /// The volumes of the channels of a device or a stream that is there
    fn channels(&self, kind: Kind, index: u32) -> Option<&[u32]> {
        let snapshot = &self.snapshot;
        match kind {
            Kind::Output => device_channels(&snapshot.sinks, index),
            Kind::Input => device_channels(&snapshot.sources, index),
            Kind::Playback => stream_channels(&snapshot.sink_inputs, index),
            Kind::Recording => stream_channels(&snapshot.source_outputs, index),
        }
    }

    /// Tells the sink what differs in the snapshot, and then that it is there
    fn publish(&mut self) {
        let outputs = self.snapshot.outputs();
        let inputs = self.snapshot.inputs();
        let playback = self.snapshot.playback(&mut self.apps);
        let recording = self.snapshot.recording(&mut self.apps);
        let cards = self.snapshot.cards();
        self.emit_lists(outputs, inputs, playback, recording, cards);
        if !self.published.available {
            self.published.available = true;
            self.emit(Event::Available(true));
        }
    }

    /// Drops what was read from a server that went away
    fn forget(&mut self) {
        self.snapshot = Snapshot::default();
        self.pending = Default::default();
        self.emit_lists(Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        if self.published.available {
            self.published.available = false;
            self.emit(Event::Available(false));
        }
    }

    fn emit_lists(
        &mut self,
        outputs: Vec<Device>,
        inputs: Vec<Device>,
        playback: Vec<Stream>,
        recording: Vec<Stream>,
        cards: Vec<Card>,
    ) {
        macro_rules! emit_changed {
            ($list:ident, $event:ident) => {
                if self.published.$list != $list {
                    self.published.$list = $list.clone();
                    self.emit(Event::$event($list));
                }
            };
        }
        emit_changed!(outputs, Outputs);
        emit_changed!(inputs, Inputs);
        emit_changed!(playback, Playback);
        emit_changed!(recording, Recording);
        emit_changed!(cards, Cards);
    }

    fn emit(&mut self, event: Event) {
        if self.listening {
            self.listening = (self.sink)(event);
        }
    }
}

fn device_channels(devices: &[RawDevice], index: u32) -> Option<&[u32]> {
    devices
        .iter()
        .find(|device| device.index == index)
        .map(|device| device.channels.as_slice())
}

fn stream_channels(streams: &[RawStream], index: u32) -> Option<&[u32]> {
    streams
        .iter()
        .find(|stream| stream.index == index)
        .map(|stream| stream.channels.as_slice())
}

/// Says when the server refuses something
fn report(what: &'static str) -> impl FnMut(bool) + 'static {
    move |success| {
        if !success {
            eprintln!("fluo-audio: the server could not {what}");
        }
    }
}

/// Waits before trying again, ignoring what is asked meanwhile
fn wait(receiver: &Receiver<Input>, duration: Duration) -> Ended {
    let end = Instant::now() + duration;
    loop {
        match receiver.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(Input::Quit) | Err(RecvTimeoutError::Disconnected) => return Ended::Quit,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return Ended::Lost,
        }
    }
}
