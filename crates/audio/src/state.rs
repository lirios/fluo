// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the server has, and what of it a user can control.

use std::collections::BTreeMap;

use crate::apps::Apps;

/// The loudest volume that can be set, where 1 is 100%
pub const MAX_VOLUME: f64 = 1.5;

/// The volume of 100%, `PA_VOLUME_NORM`
pub(crate) const NORMAL: u32 = 0x10000;

/// The `application.id` of volume controls, whose streams only draw meters
const METERS: [&str; 3] = [
    "org.PulseAudio.pavucontrol",
    "org.gnome.VolumeControl",
    "org.kde.kmixd",
];

pub(crate) type Props = BTreeMap<String, String>;

/// An output (sink) or an input (source)
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub index: u32,
    /// What the server calls it, which choosing the default takes
    pub name: String,
    /// What to show
    pub description: String,
    /// The loudest channel, where 1 is 100%
    pub volume: f64,
    pub muted: bool,
    pub is_default: bool,
}

/// What an application plays or records
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub index: u32,
    /// Empty when nothing says what the application is called
    pub app_name: String,
    /// What it plays or records, if it says more than the name of the application
    pub title: String,
    /// The name of a themed icon, or an absolute path, or empty
    pub icon: String,
    /// The loudest channel, where 1 is 100%
    pub volume: f64,
    pub muted: bool,
    /// Whether the volume can be set
    pub has_volume: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub description: String,
}

/// A sound card and what it can be used as
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub index: u32,
    pub name: String,
    pub description: String,
    /// Those that can be chosen, the preferred first
    pub profiles: Vec<Profile>,
    pub active_profile: String,
}

pub(crate) struct RawDevice {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub channels: Vec<u32>,
    pub muted: bool,
    /// Whether it records what an output plays
    pub monitor: bool,
}

pub(crate) struct RawStream {
    pub index: u32,
    /// None when a module of the server made it
    pub client: Option<u32>,
    pub props: Props,
    pub channels: Vec<u32>,
    pub muted: bool,
    pub has_volume: bool,
    /// Whether it asks only for peaks, as a level meter does
    pub peaks: bool,
}

pub(crate) struct RawProfile {
    pub name: String,
    pub description: String,
    pub priority: u32,
    pub available: bool,
}

pub(crate) struct RawCard {
    pub index: u32,
    pub name: String,
    pub description: String,
    pub profiles: Vec<RawProfile>,
    pub active_profile: String,
}

/// Everything that was last read from the server
#[derive(Default)]
pub(crate) struct Snapshot {
    pub default_sink: String,
    pub default_source: String,
    pub sinks: Vec<RawDevice>,
    pub sources: Vec<RawDevice>,
    pub sink_inputs: Vec<RawStream>,
    pub source_outputs: Vec<RawStream>,
    pub cards: Vec<RawCard>,
    pub clients: BTreeMap<u32, Props>,
}

impl Snapshot {
    pub fn outputs(&self) -> Vec<Device> {
        devices(&self.sinks, &self.default_sink)
    }

    /// Monitors of the outputs are not microphones
    pub fn inputs(&self) -> Vec<Device> {
        devices(&self.sources, &self.default_source)
    }

    pub fn playback(&self, apps: &mut Apps) -> Vec<Stream> {
        self.streams(&self.sink_inputs, apps)
    }

    pub fn recording(&self, apps: &mut Apps) -> Vec<Stream> {
        self.streams(&self.source_outputs, apps)
    }

    pub fn cards(&self) -> Vec<Card> {
        let mut cards: Vec<Card> = self.cards.iter().map(card).collect();
        cards.sort_by_key(|card| card.index);
        cards
    }

    fn streams(&self, raw: &[RawStream], apps: &mut Apps) -> Vec<Stream> {
        let mut streams: Vec<Stream> = raw
            .iter()
            .filter(|stream| of_an_application(stream))
            .map(|stream| {
                let client = stream.client.and_then(|index| self.clients.get(&index));
                let app = apps.identify(client, &stream.props);
                let title = stream
                    .props
                    .get("media.name")
                    .filter(|title| **title != app.name)
                    .cloned()
                    .unwrap_or_default();
                Stream {
                    index: stream.index,
                    app_name: app.name,
                    title,
                    icon: app.icon,
                    volume: volume(&stream.channels),
                    muted: stream.muted,
                    has_volume: stream.has_volume,
                }
            })
            .collect();
        streams.sort_by_key(|stream| stream.index);
        streams
    }
}

/// Whether a stream is one that an application opened to be heard or to record,
/// rather than part of the plumbing of the server, an event sound or a meter
fn of_an_application(stream: &RawStream) -> bool {
    let prop = |key: &str| stream.props.get(key).map(String::as_str);
    stream.client.is_some()
        && !stream.peaks
        // Loopbacks, filters and the like, also when a client loaded them
        && prop("node.virtual") != Some("true")
        && prop("node.link-group").is_none()
        && prop("media.role") != Some("event")
        && prop("stream.monitor") != Some("true")
        && !prop("application.id").is_some_and(|id| METERS.contains(&id))
}

fn devices(raw: &[RawDevice], default: &str) -> Vec<Device> {
    let mut devices: Vec<Device> = raw
        .iter()
        .filter(|device| !device.monitor)
        .map(|device| Device {
            index: device.index,
            name: device.name.clone(),
            description: if device.description.is_empty() {
                device.name.clone()
            } else {
                device.description.clone()
            },
            volume: volume(&device.channels),
            muted: device.muted,
            is_default: device.name == default,
        })
        .collect();
    devices.sort_by_key(|device| device.index);
    devices
}

fn card(raw: &RawCard) -> Card {
    let mut profiles: Vec<&RawProfile> = raw
        .profiles
        .iter()
        .filter(|profile| profile.available || profile.name == raw.active_profile)
        .collect();
    profiles.sort_by_key(|profile| std::cmp::Reverse(profile.priority));
    Card {
        index: raw.index,
        name: raw.name.clone(),
        description: if raw.description.is_empty() {
            raw.name.clone()
        } else {
            raw.description.clone()
        },
        profiles: profiles
            .into_iter()
            .map(|profile| Profile {
                name: profile.name.clone(),
                description: profile.description.clone(),
            })
            .collect(),
        active_profile: raw.active_profile.clone(),
    }
}

/// The loudest channel, where 1 is 100%
fn volume(channels: &[u32]) -> f64 {
    f64::from(channels.iter().copied().max().unwrap_or(0)) / f64::from(NORMAL)
}

/// The loudest channel to ask for, or nothing for what is not a number
pub(crate) fn raw_volume(volume: f64) -> Option<u32> {
    volume
        .is_finite()
        .then(|| (volume.clamp(0.0, MAX_VOLUME) * f64::from(NORMAL)).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(index: u32, name: &str, channels: &[u32], monitor: bool) -> RawDevice {
        RawDevice {
            index,
            name: name.into(),
            description: String::new(),
            channels: channels.to_vec(),
            muted: false,
            monitor,
        }
    }

    fn stream(index: u32, pairs: &[(&str, &str)]) -> RawStream {
        RawStream {
            index,
            client: Some(1),
            props: pairs
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            channels: vec![NORMAL, NORMAL],
            muted: false,
            has_volume: true,
            peaks: false,
        }
    }

    #[test]
    fn lists_devices_without_monitors_and_marks_the_default() {
        let snapshot = Snapshot {
            default_source: "mic".into(),
            sources: vec![
                device(7, "usb", &[NORMAL / 2], false),
                device(3, "mic", &[NORMAL / 4, NORMAL], false),
                device(4, "speakers.monitor", &[NORMAL], true),
            ],
            ..Snapshot::default()
        };
        let inputs = snapshot.inputs();
        assert_eq!(inputs.len(), 2);
        assert_eq!((inputs[0].index, inputs[0].is_default), (3, true));
        // The loudest channel, and the name where there is no description
        assert_eq!(inputs[0].volume, 1.0);
        assert_eq!(inputs[0].description, "mic");
        assert_eq!((inputs[1].index, inputs[1].is_default), (7, false));
        assert_eq!(inputs[1].volume, 0.5);
    }

    #[test]
    fn leaves_out_what_no_application_opened() {
        let mut module = stream(2, &[]);
        module.client = None;
        let mut meter = stream(7, &[]);
        meter.peaks = true;
        let snapshot = Snapshot {
            sink_inputs: vec![
                stream(1, &[("application.name", "Player"), ("media.name", "Song")]),
                module,
                stream(3, &[("media.role", "event")]),
                stream(4, &[("node.virtual", "true")]),
                stream(5, &[("node.link-group", "loopback-1")]),
                stream(6, &[("stream.monitor", "true")]),
                meter,
                stream(8, &[("application.id", "org.PulseAudio.pavucontrol")]),
                // Records what is played, which is not a meter
                stream(9, &[("stream.capture.sink", "true")]),
            ],
            ..Snapshot::default()
        };
        let mut apps = Apps::new(Vec::new(), None);
        let playback = snapshot.playback(&mut apps);
        assert_eq!(playback.iter().map(|s| s.index).collect::<Vec<_>>(), [1, 9]);
        assert_eq!(playback[0].app_name, "Player");
        assert_eq!(playback[0].title, "Song");
    }

    #[test]
    fn names_a_stream_after_its_client_and_drops_a_title_that_repeats_it() {
        let snapshot = Snapshot {
            clients: [(
                1,
                [("application.name".to_string(), "Recorder".to_string())].into(),
            )]
            .into(),
            source_outputs: vec![stream(1, &[("media.name", "Recorder")])],
            ..Snapshot::default()
        };
        let recording = snapshot.recording(&mut Apps::new(Vec::new(), None));
        assert_eq!(recording[0].app_name, "Recorder");
        assert_eq!(recording[0].title, "");
    }

    #[test]
    fn offers_the_available_profiles_and_the_active_one() {
        let profile = |name: &str, priority, available| RawProfile {
            name: name.into(),
            description: name.to_uppercase(),
            priority,
            available,
        };
        let snapshot = Snapshot {
            cards: vec![RawCard {
                index: 1,
                name: "card".into(),
                description: "Built-in Audio".into(),
                profiles: vec![
                    profile("off", 0, true),
                    profile("hdmi", 20, false),
                    profile("analog", 60, true),
                    profile("unplugged", 40, false),
                ],
                active_profile: "hdmi".into(),
            }],
            ..Snapshot::default()
        };
        let cards = snapshot.cards();
        assert_eq!(cards[0].description, "Built-in Audio");
        assert_eq!(
            cards[0]
                .profiles
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["analog", "hdmi", "off"]
        );
    }

    #[test]
    fn limits_the_volume_that_is_asked_for() {
        assert_eq!(raw_volume(1.0), Some(NORMAL));
        assert_eq!(raw_volume(2.0), Some(NORMAL * 3 / 2));
        assert_eq!(raw_volume(-1.0), Some(0));
        assert_eq!(raw_volume(f64::NAN), None);
    }
}
