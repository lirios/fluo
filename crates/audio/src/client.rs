// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading the lists of the server with libpulse, as plain data.
//!
//! Everything here runs with the lock of the mainloop held, and every callback
//! on the thread of the mainloop.

use libpulse_binding::{
    callbacks::ListResult,
    context::{
        Context,
        introspect::{
            CardInfo, ClientInfo, ServerInfo, SinkInfo, SinkInputInfo, SourceInfo, SourceOutputInfo,
        },
        subscribe::{Facility, InterestMaskSet},
    },
    proplist::{Proplist, properties},
    volume::ChannelVolumes,
};

use crate::state::{Props, RawCard, RawDevice, RawProfile, RawStream};

/// What is read from the server, each as a whole
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    Server,
    Sinks,
    Sources,
    SinkInputs,
    SourceOutputs,
    Cards,
    Clients,
}

impl List {
    pub const ALL: [List; 7] = [
        List::Server,
        List::Sinks,
        List::Sources,
        List::SinkInputs,
        List::SourceOutputs,
        List::Cards,
        List::Clients,
    ];

    /// The list that an event says has changed
    pub fn of(facility: Facility) -> Option<List> {
        Some(match facility {
            Facility::Server => List::Server,
            Facility::Sink => List::Sinks,
            Facility::Source => List::Sources,
            Facility::SinkInput => List::SinkInputs,
            Facility::SourceOutput => List::SourceOutputs,
            Facility::Card => List::Cards,
            Facility::Client => List::Clients,
            _ => return None,
        })
    }

    /// The events that the lists need
    pub fn interests() -> InterestMaskSet {
        InterestMaskSet::SERVER
            | InterestMaskSet::SINK
            | InterestMaskSet::SOURCE
            | InterestMaskSet::SINK_INPUT
            | InterestMaskSet::SOURCE_OUTPUT
            | InterestMaskSet::CARD
            | InterestMaskSet::CLIENT
    }
}

/// The answer to [`read`]
pub(crate) enum Reply {
    Server {
        default_sink: String,
        default_source: String,
    },
    Sinks(Vec<RawDevice>),
    Sources(Vec<RawDevice>),
    SinkInputs(Vec<RawStream>),
    SourceOutputs(Vec<RawStream>),
    Cards(Vec<RawCard>),
    Clients(Vec<(u32, Props)>),
    /// The server did not answer
    Failed(List),
}

/// Asks for a list, which `reply` gets once it is complete
pub(crate) fn read(context: &Context, list: List, reply: impl Fn(Reply) + 'static) {
    let introspect = context.introspect();
    macro_rules! list {
        ($get:ident, $convert:ident, $variant:ident) => {{
            let mut items = Vec::new();
            introspect.$get(move |result| match result {
                ListResult::Item(info) => items.push($convert(info)),
                ListResult::End => reply(Reply::$variant(std::mem::take(&mut items))),
                ListResult::Error => reply(Reply::Failed(list)),
            });
        }};
    }
    match list {
        List::Server => {
            introspect.get_server_info(move |info| reply(server(info)));
        }
        List::Sinks => list!(get_sink_info_list, sink, Sinks),
        List::Sources => list!(get_source_info_list, source, Sources),
        List::SinkInputs => list!(get_sink_input_info_list, sink_input, SinkInputs),
        List::SourceOutputs => list!(get_source_output_info_list, source_output, SourceOutputs),
        List::Cards => list!(get_card_info_list, card, Cards),
        List::Clients => list!(get_client_info_list, client, Clients),
    }
}

/// The volumes of the channels, to give back to the server
pub(crate) fn channel_volumes(channels: &[u32]) -> ChannelVolumes {
    let mut volumes = ChannelVolumes::default();
    volumes.set_len(u8::try_from(channels.len()).unwrap_or(0));
    for (volume, raw) in volumes.get_mut().iter_mut().zip(channels) {
        volume.0 = *raw;
    }
    volumes
}

fn channels(volumes: &ChannelVolumes) -> Vec<u32> {
    volumes.get().iter().map(|volume| volume.0).collect()
}

fn props(proplist: &Proplist) -> Props {
    proplist
        .iter()
        .filter_map(|key| {
            let value = proplist.get_str(&key)?;
            Some((key, value))
        })
        .collect()
}

fn owned(text: &Option<std::borrow::Cow<'_, str>>) -> String {
    text.as_deref().unwrap_or_default().to_owned()
}

fn server(info: &ServerInfo) -> Reply {
    Reply::Server {
        default_sink: owned(&info.default_sink_name),
        default_source: owned(&info.default_source_name),
    }
}

fn sink(info: &SinkInfo) -> RawDevice {
    RawDevice {
        index: info.index,
        name: owned(&info.name),
        description: owned(&info.description),
        channels: channels(&info.volume),
        muted: info.mute,
        monitor: false,
    }
}

fn source(info: &SourceInfo) -> RawDevice {
    RawDevice {
        index: info.index,
        name: owned(&info.name),
        description: owned(&info.description),
        channels: channels(&info.volume),
        muted: info.mute,
        monitor: info.monitor_of_sink.is_some(),
    }
}

fn peaks(resample_method: Option<&str>) -> bool {
    resample_method == Some("peaks")
}

fn sink_input(info: &SinkInputInfo) -> RawStream {
    RawStream {
        index: info.index,
        client: info.client,
        props: props(&info.proplist),
        channels: channels(&info.volume),
        muted: info.mute,
        has_volume: info.has_volume && info.volume_writable,
        peaks: peaks(info.resample_method.as_deref()),
    }
}

fn source_output(info: &SourceOutputInfo) -> RawStream {
    RawStream {
        index: info.index,
        client: info.client,
        props: props(&info.proplist),
        channels: channels(&info.volume),
        muted: info.mute,
        has_volume: info.has_volume && info.volume_writable,
        peaks: peaks(info.resample_method.as_deref()),
    }
}

fn card(info: &CardInfo) -> RawCard {
    RawCard {
        index: info.index,
        name: owned(&info.name),
        description: info
            .proplist
            .get_str(properties::DEVICE_DESCRIPTION)
            .unwrap_or_default(),
        profiles: info
            .profiles
            .iter()
            .map(|profile| RawProfile {
                name: owned(&profile.name),
                description: owned(&profile.description),
                priority: profile.priority,
                available: profile.available,
            })
            .collect(),
        active_profile: info
            .active_profile
            .as_ref()
            .map(|profile| owned(&profile.name))
            .unwrap_or_default(),
    }
}

fn client(info: &ClientInfo) -> (u32, Props) {
    let mut props = props(&info.proplist);
    if let Some(name) = info.name.as_deref() {
        props
            .entry("application.name".into())
            .or_insert_with(|| name.to_owned());
    }
    (info.index, props)
}
