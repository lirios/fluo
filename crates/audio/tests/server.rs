// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The service against a private sound server.

mod common;

use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use common::SoundServer;
use fluo_audio::{Card, Device, Event, Kind, Service, Stream};
use tempfile::TempDir;

/// What the service last reported
struct Watch {
    service: Service,
    events: Receiver<Event>,
    available: bool,
    outputs: Vec<Device>,
    inputs: Vec<Device>,
    playback: Vec<Stream>,
    recording: Vec<Stream>,
    cards: Vec<Card>,
}

impl Watch {
    fn new(address: String) -> Watch {
        let (sender, events) = mpsc::channel();
        Watch {
            service: Service::start_on(address, move |event| sender.send(event).is_ok()),
            events,
            available: false,
            outputs: Vec::new(),
            inputs: Vec::new(),
            playback: Vec::new(),
            recording: Vec::new(),
            cards: Vec::new(),
        }
    }

    /// Takes events until `condition` holds
    #[track_caller]
    fn wait(&mut self, what: &str, mut condition: impl FnMut(&Watch) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !condition(self) {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(event) = self.events.recv_timeout(left) else {
                panic!(
                    "timed out waiting for {what}: {:?} {:?} {:?} {:?}",
                    self.outputs, self.inputs, self.playback, self.recording
                );
            };
            match event {
                Event::Available(available) => self.available = available,
                Event::Outputs(list) => self.outputs = list,
                Event::Inputs(list) => self.inputs = list,
                Event::Playback(list) => self.playback = list,
                Event::Recording(list) => self.recording = list,
                Event::Cards(list) => self.cards = list,
            }
        }
    }

    fn output(&self, name: &str) -> Option<&Device> {
        self.outputs.iter().find(|device| device.name == name)
    }

    fn input(&self, name: &str) -> Option<&Device> {
        self.inputs.iter().find(|device| device.name == name)
    }

    fn played(&self, app: &str) -> Option<&Stream> {
        self.playback.iter().find(|stream| stream.app_name == app)
    }

    fn recorded(&self, app: &str) -> Option<&Stream> {
        self.recording.iter().find(|stream| stream.app_name == app)
    }
}

fn server() -> Option<(SoundServer, TempDir)> {
    let dir = tempfile::tempdir().unwrap();
    let server = SoundServer::start(dir.path())?;
    Some((server, dir))
}

#[test]
fn reports_nothing_without_a_server() {
    let dir = tempfile::tempdir().unwrap();
    let watch = Watch::new(format!("unix:{}", dir.path().join("none").display()));
    assert!(
        watch
            .events
            .recv_timeout(Duration::from_millis(500))
            .is_err()
    );
    // Asking for something is not an error either
    assert!(watch.service.set_volume(Kind::Output, 0, 0.5));
    assert!(watch.service.set_default_output("speakers"));
}

#[test]
fn lists_the_devices_and_follows_them() {
    let Some((server, _dir)) = server() else {
        return;
    };
    let speakers = server.add_output("speakers", "Speakers");
    let mut watch = Watch::new(server.address());
    watch.wait("the server", |w| w.available);
    // wireplumber takes a moment to make it the default one
    watch.wait("the default output", |w| {
        w.output("speakers").is_some_and(|d| d.is_default)
    });
    let device = watch.output("speakers").unwrap();
    assert_eq!(device.description, "Speakers");
    assert_eq!(device.volume, 1.0);
    assert!(!device.muted);
    // The monitor of an output is not an input
    assert_eq!(watch.inputs, []);
    assert_eq!(watch.cards, []);

    // Plugged in and out while it runs
    server.add_input("mic");
    watch.wait("the new input", |w| {
        w.input("mic").is_some_and(|d| d.is_default)
    });
    server.pactl(&["unload-module", &speakers]);
    watch.wait("the removal", |w| w.output("speakers").is_none());
}

#[test]
fn changes_the_devices_and_sees_the_changes_of_others() {
    let Some((server, _dir)) = server() else {
        return;
    };
    server.add_output("speakers", "Speakers");
    server.add_output("hdmi", "HDMI");
    server.add_input("mic");
    server.add_input("webcam");
    server.pactl(&["set-default-sink", "speakers"]);
    server.pactl(&["set-default-source", "mic"]);
    let mut watch = Watch::new(server.address());
    watch.wait("the server", |w| w.available);
    let output = watch.output("speakers").unwrap().index;
    let input = watch.input("mic").unwrap().index;

    watch.service.set_volume(Kind::Output, output, 1.2);
    watch.wait("the volume", |w| {
        w.output("speakers")
            .is_some_and(|d| (d.volume - 1.2).abs() < 0.001)
    });
    assert_eq!(
        server.volume("get-sink-volume", "speakers"),
        ["120%", "120%"]
    );
    // No louder than 150%
    watch.service.set_volume(Kind::Output, output, 2.0);
    watch.wait("the loudest volume", |w| {
        w.output("speakers").is_some_and(|d| d.volume == 1.5)
    });
    watch.service.set_muted(Kind::Output, output, true);
    watch.wait("the mute", |w| w.output("speakers").unwrap().muted);
    assert_eq!(server.pactl(&["get-sink-mute", "speakers"]), "Mute: yes");

    watch.service.set_volume(Kind::Input, input, 0.5);
    watch.service.set_muted(Kind::Input, input, true);
    watch.wait("the input", |w| {
        w.input("mic").is_some_and(|d| d.muted && d.volume == 0.5)
    });
    assert_eq!(server.volume("get-source-volume", "mic"), ["50%", "50%"]);

    watch.service.set_default_output("hdmi");
    watch.service.set_default_input("webcam");
    watch.wait("the defaults", |w| {
        w.output("hdmi").is_some_and(|d| d.is_default)
            && w.input("webcam").is_some_and(|d| d.is_default)
            && !w.output("speakers").unwrap().is_default
    });
    assert_eq!(server.pactl(&["get-default-sink"]), "hdmi");
    assert_eq!(server.pactl(&["get-default-source"]), "webcam");

    // Changes made elsewhere, with the channels unbalanced
    server.pactl(&["set-sink-volume", "speakers", "80%", "40%"]);
    server.pactl(&["set-sink-mute", "speakers", "0"]);
    server.pactl(&["set-default-sink", "speakers"]);
    watch.wait("the other changes", |w| {
        w.output("speakers")
            .is_some_and(|d| !d.muted && d.is_default && (d.volume - 0.8).abs() < 0.001)
    });
    // The balance is kept
    watch.service.set_volume(Kind::Output, output, 0.4);
    watch.wait("the quieter volume", |w| {
        (w.output("speakers").unwrap().volume - 0.4).abs() < 0.001
    });
    assert_eq!(server.volume("get-sink-volume", "speakers"), ["40%", "20%"]);
}

#[test]
fn lists_and_changes_the_streams_of_applications() {
    let Some((server, _dir)) = server() else {
        return;
    };
    server.add_output("speakers", "Speakers");
    server.add_output("hdmi", "HDMI");
    server.add_input("mic");
    let mut watch = Watch::new(server.address());
    watch.wait("the server", |w| w.available);

    // Plumbing of the server and an event sound, which are not listed
    server.pactl(&["load-module", "module-loopback", "source=mic", "sink=hdmi"]);
    server.pactl(&[
        "load-module",
        "module-remap-sink",
        "sink_name=remapped",
        "master=speakers",
    ]);
    server.pactl(&[
        "load-module",
        "module-combine-sink",
        "sink_name=combined",
        "slaves=speakers,hdmi",
    ]);
    let _beep = server.play(&["application.name=Beeper", "media.role=event"]);
    let _meter = server.record(&[
        "application.name=Meter",
        "application.id=org.PulseAudio.pavucontrol",
    ]);
    let player = server.play(&[
        "application.name=Test Player",
        "application.icon_name=test-icon",
        "media.name=A song",
    ]);
    let _recorder = server.record(&["application.name=Test Recorder"]);

    // A new stream starts silent, and WirePlumber then gives it its volume,
    // over anything set before that
    watch.wait("the streams", |w| {
        w.played("Test Player").is_some_and(|s| s.volume == 1.0)
            && w.recorded("Test Recorder").is_some_and(|s| s.volume == 1.0)
    });
    watch.wait("the new output", |w| w.output("combined").is_some());
    let stream = watch.played("Test Player").unwrap();
    assert_eq!(stream.title, "A song");
    assert_eq!(stream.icon, "test-icon");
    assert!(stream.has_volume);
    let played = stream.index;
    let recorded = watch.recorded("Test Recorder").unwrap().index;

    watch.service.set_volume(Kind::Playback, played, 0.3);
    watch.service.set_muted(Kind::Playback, played, true);
    watch.service.set_volume(Kind::Recording, recorded, 1.1);
    watch.service.set_muted(Kind::Recording, recorded, true);
    watch.wait("the volumes", |w| {
        let played = w.played("Test Player").unwrap();
        let recorded = w.recorded("Test Recorder").unwrap();
        played.muted
            && (played.volume - 0.3).abs() < 0.001
            && recorded.muted
            && (recorded.volume - 1.1).abs() < 0.001
    });
    // Only the applications' own streams
    assert_eq!(
        watch
            .playback
            .iter()
            .map(|s| &s.app_name)
            .collect::<Vec<_>>(),
        ["Test Player"]
    );
    assert_eq!(
        watch
            .recording
            .iter()
            .map(|s| &s.app_name)
            .collect::<Vec<_>>(),
        ["Test Recorder"]
    );

    drop(player);
    watch.wait("the end of the stream", |w| w.playback.is_empty());
}

#[test]
fn survives_a_server_restart() {
    let Some((mut server, _dir)) = server() else {
        return;
    };
    server.add_output("speakers", "Speakers");
    let mut watch = Watch::new(server.address());
    watch.wait("the server", |w| w.available);

    server.stop_pulse();
    watch.wait("the server to go", |w| !w.available);
    assert_eq!(watch.outputs, []);

    server.start_pulse();
    server.add_output("headphones", "Headphones");
    watch.wait("the server to come back", |w| {
        w.available && w.output("headphones").is_some()
    });
}
