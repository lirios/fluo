// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.Audio`, against a private sound server. The
//! logic behind it is tested in `fluo-audio`.

mod common;
#[path = "../crates/audio/tests/common/mod.rs"]
mod sound;

use fluo_qml_tests::Qml;
use sound::SoundServer;

// A delegate for each row, as a view has, counting how many were made
const MEMBERS: &str = r#"
    readonly property var audio: Audio
    property int created: 0

    readonly property Instantiator outputs: Instantiator {
        model: Audio.outputs
        delegate: QtObject {
            required property int key
            required property string name
            required property string description
            required property real volume
            required property bool muted
            required property bool isDefault

            Component.onCompleted: root.created++
        }
    }
    readonly property Instantiator inputs: Instantiator {
        model: Audio.inputs
        delegate: QtObject {
            required property int key
            required property string name
            required property real volume
            required property bool isDefault
        }
    }
    readonly property Instantiator playback: Instantiator {
        model: Audio.playback
        delegate: QtObject {
            required property int key
            required property string name
            required property string description
            required property string iconName
            required property bool hasVolume
            required property real volume
            required property bool muted
        }
    }
    readonly property Instantiator recording: Instantiator {
        model: Audio.recording
        delegate: QtObject {
            required property int key
            required property string name
            required property bool muted
        }
    }

    function rows(instantiator) {
        return Array.from({ length: instantiator.count }, (_, i) => instantiator.objectAt(i));
    }

    function output(name) {
        return rows(outputs).find(row => row.name === name) ?? null;
    }

    function input(name) {
        return rows(inputs).find(row => row.name === name) ?? null;
    }
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };
    let dir = setup.dir.path().join("sound");
    let server = SoundServer::start(&dir);
    // Never the server of the session: without a private one, there is none
    let address = server.as_ref().map_or_else(
        || format!("unix:{}", dir.join("none").display()),
        SoundServer::address,
    );
    // Safety: there is no other thread yet
    unsafe { std::env::set_var("PULSE_SERVER", address) };
    let Some(mut server) = server else {
        let mut qml = Qml::load(&setup.modules, "Fluo.Services.Audio", MEMBERS);
        assert_eq!(qml.eval("audio.available"), "false");
        return;
    };
    server.add_output("speakers", "Speakers");
    server.add_output("hdmi", "HDMI");
    server.add_input("mic");
    server.pactl(&["set-default-sink", "speakers"]);

    let mut qml = Qml::load(&setup.modules, "Fluo.Services.Audio", MEMBERS);
    qml.wait_for("audio.available", "true");
    qml.wait_for("output('speakers')?.isDefault", "true");
    assert_eq!(qml.eval("audio.outputs.count"), "2");
    assert_eq!(qml.eval("output('speakers').description"), "Speakers");
    assert_eq!(qml.eval("output('speakers').volume"), "1");
    assert_eq!(qml.eval("output('speakers').muted"), "false");
    qml.wait_for("input('mic')?.isDefault", "true");
    assert_eq!(qml.eval("audio.inputs.count"), "1");
    assert_eq!(qml.eval("audio.cards.count"), "0");

    // It sets the devices, and the rows change in place
    qml.eval(
        "audio.setVolume(Audio.Output, output('speakers').key, 1.25);
         audio.setMuted(Audio.Output, output('speakers').key, true);
         audio.setDefaultOutput('hdmi')",
    );
    qml.wait_for("output('speakers').volume", "1.25");
    qml.wait_for("output('speakers').muted", "true");
    qml.wait_for("output('hdmi').isDefault", "true");
    qml.wait_for("output('speakers').isDefault", "false");
    assert_eq!(qml.eval("created"), "2");
    assert_eq!(
        server.volume("get-sink-volume", "speakers"),
        ["125%", "125%"]
    );

    // It follows the devices that come and go, keeping the others
    server.add_output("headphones", "Headphones");
    qml.wait_for("audio.outputs.count", "3");
    assert_eq!(qml.eval("created"), "3");

    // It lists what applications play and record
    let _player = server.play(&[
        "application.name=Test Player",
        "application.icon_name=test-icon",
        "media.name=A song",
    ]);
    let _recorder = server.record(&["application.name=Test Recorder"]);
    qml.wait_for("audio.playback.count", "1");
    qml.wait_for("audio.recording.count", "1");
    assert_eq!(
        qml.eval(
            "const stream = playback.objectAt(0);
             [stream.name, stream.description, stream.iconName, stream.hasVolume].join()"
        ),
        "Test Player,A song,test-icon,true"
    );
    // A new stream starts silent, and WirePlumber then gives it its volume,
    // over anything set before that
    qml.wait_for("playback.objectAt(0).volume", "1");
    qml.eval(
        "audio.setVolume(Audio.Playback, playback.objectAt(0).key, 0.5);
         audio.setMuted(Audio.Recording, recording.objectAt(0).key, true)",
    );
    qml.wait_for("playback.objectAt(0).volume", "0.5");
    qml.wait_for("recording.objectAt(0).muted", "true");

    // Without a server, there is nothing
    server.stop_pulse();
    qml.wait_for("audio.available", "false");
    qml.wait_for(
        "[audio.outputs, audio.inputs, audio.playback, audio.recording]
             .map(list => list.count).join()",
        "0,0,0,0",
    );
}
