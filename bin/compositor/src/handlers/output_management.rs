// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Server side of `wlr-output-management-unstable-v1`, which tools such as
//! `wlr-randr` and `kanshi` use to list the screens and to set them up.

use std::sync::Mutex;

use smithay::{
    output::Mode,
    reexports::{
        wayland_protocols_wlr::output_management::v1::server::{
            zwlr_output_configuration_head_v1::{self, ZwlrOutputConfigurationHeadV1},
            zwlr_output_configuration_v1::{self, ZwlrOutputConfigurationV1},
            zwlr_output_head_v1::{self, AdaptiveSyncState, ZwlrOutputHeadV1},
            zwlr_output_manager_v1::{self, ZwlrOutputManagerV1},
            zwlr_output_mode_v1::{self, ZwlrOutputModeV1},
        },
        wayland_server::{
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
            backend::ClientId,
        },
    },
    utils::{Logical, Point, Size, Transform},
};

use crate::{
    outputs::{Screen, ScreenState},
    state::Aurora,
};

const VERSION: u32 = 4;

/// Scales beyond these leave nothing to see
const SCALES: std::ops::RangeInclusive<f64> = 0.25..=10.0;
/// The largest width or height of a custom mode
const MAX_SIZE: i32 = 16384;
/// For a custom mode that does not say
const DEFAULT_REFRESH: i32 = 60_000;

/// What sets the screens up as they are asked to be. The backends do.
pub(crate) trait ScreenBackend {
    /// Whether these screens can be set up like this, as far as it can tell
    /// without doing it
    fn test_screens(&self, aurora: &Aurora, states: &[ScreenState]) -> Result<(), String>;

    /// Makes the screens and the layout what `aurora.screens` says
    fn follow_screens(&mut self, aurora: &mut Aurora) -> Result<(), String>;
}

/// What clients are told about a screen.
#[derive(Clone, Debug, PartialEq)]
struct Head {
    state: ScreenState,
    /// Where it is while it is on, wherever it was put
    location: Point<i32, Logical>,
    description: String,
    make: String,
    model: String,
    serial: Option<String>,
    size_mm: (i32, i32),
    modes: Vec<Mode>,
    preferred: Option<Mode>,
}

impl Head {
    fn of(screen: &Screen) -> Self {
        let output = &screen.output;
        let physical = output.physical_properties();
        Self {
            state: ScreenState::of(screen),
            location: output.current_location(),
            description: output.description(),
            make: physical.make,
            model: physical.model,
            serial: screen.serial.clone(),
            size_mm: (physical.size.w, physical.size.h),
            modes: output.modes(),
            preferred: output.preferred_mode(),
        }
    }

    /// Whether only what can change about a head did.
    fn is_same_monitor(&self, other: &Head) -> bool {
        self.state.name == other.state.name
            && self.description == other.description
            && self.serial == other.serial
            && self.size_mm == other.size_mm
            && self.preferred == other.preferred
    }
}

/// The objects a client has for a head
struct ClientHead {
    name: String,
    resource: ZwlrOutputHeadV1,
    modes: Vec<(Mode, ZwlrOutputModeV1)>,
}

impl ClientHead {
    fn announce_mode(&mut self, display: &DisplayHandle, client: &Client, head: &Head, mode: Mode) {
        let Ok(resource) = client.create_resource::<ZwlrOutputModeV1, ModeData, Aurora>(
            display,
            self.resource.version().min(3),
            ModeData {
                head: self.name.clone(),
                mode,
            },
        ) else {
            return;
        };
        self.resource.mode(&resource);
        resource.size(mode.size.w, mode.size.h);
        resource.refresh(mode.refresh);
        if head.preferred == Some(mode) {
            resource.preferred();
        }
        self.modes.push((mode, resource));
    }

    /// Sends what changed since `old`, or everything without it.
    fn update(&mut self, display: &DisplayHandle, client: &Client, old: Option<&Head>, new: &Head) {
        for mode in &new.modes {
            if !self.modes.iter().any(|(known, _)| known == mode) {
                self.announce_mode(display, client, new, *mode);
            }
        }
        // What does not matter while it is off is sent when it is on again
        let shown = old.filter(|old| old.state.enabled);
        if old.is_none_or(|old| old.state.enabled != new.state.enabled) {
            self.resource.enabled(new.state.enabled.into());
        }
        if new.state.enabled {
            if shown.is_none_or(|old| old.state.mode != new.state.mode)
                && let Some((_, mode)) = self
                    .modes
                    .iter()
                    .find(|(mode, _)| Some(*mode) == new.state.mode)
            {
                self.resource.current_mode(mode);
            }
            if shown.is_none_or(|old| old.location != new.location) {
                self.resource.position(new.location.x, new.location.y);
            }
            if shown.is_none_or(|old| old.state.transform != new.state.transform) {
                self.resource.transform(new.state.transform.into());
            }
            if shown.is_none_or(|old| old.state.scale != new.state.scale) {
                self.resource.scale(new.state.scale);
            }
        }
        // After another mode took the place of the current one
        self.modes.retain(|(mode, resource)| {
            let there = new.modes.contains(mode);
            if !there {
                resource.finished();
            }
            there
        });
    }

    fn finish(self) {
        for (_, mode) in &self.modes {
            mode.finished();
        }
        self.resource.finished();
    }
}

/// A client that follows the heads
struct Manager {
    resource: ZwlrOutputManagerV1,
    heads: Vec<ClientHead>,
}

impl Manager {
    fn announce(&mut self, display: &DisplayHandle, client: &Client, head: &Head) {
        let version = self.resource.version();
        let name = head.state.name.clone();
        let Ok(resource) = client.create_resource::<ZwlrOutputHeadV1, HeadData, Aurora>(
            display,
            version,
            HeadData(name.clone()),
        ) else {
            return;
        };
        self.resource.head(&resource);
        resource.name(name.clone());
        resource.description(head.description.clone());
        if head.size_mm.0 > 0 && head.size_mm.1 > 0 {
            resource.physical_size(head.size_mm.0, head.size_mm.1);
        }
        if version >= zwlr_output_head_v1::EVT_MAKE_SINCE {
            resource.make(head.make.clone());
            resource.model(head.model.clone());
            if let Some(serial) = &head.serial {
                resource.serial_number(serial.clone());
            }
        }
        if version >= zwlr_output_head_v1::EVT_ADAPTIVE_SYNC_SINCE {
            resource.adaptive_sync(AdaptiveSyncState::Disabled);
        }
        let mut client_head = ClientHead {
            name,
            resource,
            modes: Vec::new(),
        };
        client_head.update(display, client, None, head);
        self.heads.push(client_head);
    }
}

/// A configuration to test or apply
pub(crate) struct ScreensRequest {
    states: Vec<ScreenState>,
    test: bool,
    resource: ZwlrOutputConfigurationV1,
}

pub(crate) struct OutputManagement {
    managers: Vec<Manager>,
    /// The heads as clients know them
    heads: Vec<Head>,
    /// Counts the changes to them
    serial: u32,
    requests: Vec<ScreensRequest>,
}

impl OutputManagement {
    pub(crate) fn new(display: &DisplayHandle) -> Self {
        display.create_global::<Aurora, ZwlrOutputManagerV1, ()>(VERSION, ());
        Self {
            managers: Vec::new(),
            heads: Vec::new(),
            serial: 0,
            requests: Vec::new(),
        }
    }
}

/// The name of the screen of a head
pub(crate) struct HeadData(String);

pub(crate) struct ModeData {
    /// The name of the screen it is a mode of
    head: String,
    mode: Mode,
}

/// What a client wants of one head so far
#[derive(Clone, Default)]
struct HeadChanges {
    mode: Option<Mode>,
    position: Option<Point<i32, Logical>>,
    transform: Option<Transform>,
    scale: Option<f64>,
    adaptive_sync: Option<bool>,
}

pub(crate) struct ConfigurationData {
    serial: u32,
    pending: Mutex<Pending>,
}

#[derive(Default)]
struct Pending {
    /// By the name of the screen, with nothing for one to turn off
    heads: Vec<(String, Option<HeadChanges>)>,
    used: bool,
}

pub(crate) struct ConfigurationHeadData {
    configuration: ZwlrOutputConfigurationV1,
    head: String,
}

/// The states that a configuration describes, from the current ones.
fn wanted_states(
    screens: &[(ScreenState, Option<Mode>)],
    heads: &[(String, Option<HeadChanges>)],
) -> Result<Vec<ScreenState>, String> {
    let states: Vec<_> = screens
        .iter()
        .map(|(state, preferred)| {
            let mut state = state.clone();
            let changes = heads.iter().find(|(name, _)| *name == state.name);
            let Some((name, changes)) = changes else {
                return Ok(state);
            };
            state.enabled = changes.is_some();
            let Some(changes) = changes else {
                return Ok(state);
            };
            state.mode = changes.mode.or(state.mode).or(*preferred);
            state.position = changes.position.or(state.position);
            state.transform = changes.transform.unwrap_or(state.transform);
            state.scale = changes.scale.unwrap_or(state.scale);
            if changes.adaptive_sync == Some(true) {
                return Err(format!("{name} has no adaptive sync"));
            }
            if !SCALES.contains(&state.scale) {
                return Err(format!("{} is not a usable scale", state.scale));
            }
            if let Some(Size { w, h, .. }) = state.mode.map(|mode| mode.size)
                && (w > MAX_SIZE || h > MAX_SIZE)
            {
                return Err(format!("{w}x{h} is too large"));
            }
            Ok(state)
        })
        .collect::<Result<_, _>>()?;
    if !states.iter().any(|state| state.enabled) {
        return Err("that would turn every screen off".into());
    }
    Ok(states)
}

impl Aurora {
    /// Tells clients what changed about the screens since the last time.
    pub(crate) fn sync_output_management(&mut self) {
        let heads: Vec<_> = self.screens.iter().map(Head::of).collect();
        let management = &mut self.output_management;
        if heads == management.heads {
            return;
        }
        let old = std::mem::replace(&mut management.heads, heads);
        management.serial = management.serial.wrapping_add(1);
        for manager in &mut management.managers {
            let Some(client) = manager.resource.client() else {
                continue;
            };
            for known in std::mem::take(&mut manager.heads) {
                let before = old.iter().find(|head| head.state.name == known.name);
                let stays = management
                    .heads
                    .iter()
                    .any(|head| before.is_some_and(|before| before.is_same_monitor(head)));
                if stays {
                    manager.heads.push(known);
                } else {
                    known.finish();
                }
            }
            for head in &management.heads {
                let name = &head.state.name;
                match manager.heads.iter_mut().find(|known| known.name == *name) {
                    Some(known) => {
                        let before = old.iter().find(|before| before.state.name == *name);
                        known.update(&self.display, &client, before, head);
                    }
                    None => manager.announce(&self.display, &client, head),
                }
            }
            manager.resource.done(management.serial);
        }
    }

    /// Does what clients asked for since the last time.
    pub(crate) fn fulfil_screen_requests(&mut self, backend: &mut impl ScreenBackend) {
        for request in std::mem::take(&mut self.output_management.requests) {
            let result = if request.test {
                backend.test_screens(self, &request.states)
            } else {
                self.set_up_screens(backend, &request.states)
            };
            match result {
                Ok(()) => request.resource.succeeded(),
                Err(error) => {
                    if !request.test {
                        eprintln!("Could not set the screens up as asked: {error}");
                    }
                    request.resource.failed();
                }
            }
        }
    }

    /// Sets the screens up, or leaves them as they were.
    fn set_up_screens(
        &mut self,
        backend: &mut impl ScreenBackend,
        states: &[ScreenState],
    ) -> Result<(), String> {
        backend.test_screens(self, states)?;
        let old = self.screens.states();
        self.screens.set_states(states);
        backend.follow_screens(self).inspect_err(|_| {
            self.screens.set_states(&old);
            if let Err(error) = backend.follow_screens(self) {
                eprintln!("Could not set the screens up as they were: {error}");
            }
        })
    }
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for Aurora {
    fn bind(
        state: &mut Self,
        display: &DisplayHandle,
        client: &Client,
        resource: New<ZwlrOutputManagerV1>,
        _data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        // The heads are then the ones that everyone knows
        state.sync_output_management();
        let management = &mut state.output_management;
        let mut manager = Manager {
            resource: data_init.init(resource, ()),
            heads: Vec::new(),
        };
        for head in &management.heads {
            manager.announce(display, client, head);
        }
        manager.resource.done(management.serial);
        management.managers.push(manager);
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrOutputManagerV1,
        request: zwlr_output_manager_v1::Request,
        _data: &(),
        _display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_output_manager_v1::Request::CreateConfiguration { id, serial } => {
                data_init.init(
                    id,
                    ConfigurationData {
                        serial,
                        pending: Mutex::default(),
                    },
                );
            }
            zwlr_output_manager_v1::Request::Stop => {
                let managers = &mut state.output_management.managers;
                managers.retain(|manager| manager.resource != *resource);
                resource.finished();
            }
            _ => {}
        }
    }

    fn destroyed(state: &mut Self, _client: ClientId, resource: &ZwlrOutputManagerV1, _data: &()) {
        let managers = &mut state.output_management.managers;
        managers.retain(|manager| manager.resource != *resource);
    }
}

impl Dispatch<ZwlrOutputHeadV1, HeadData> for Aurora {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputHeadV1,
        _request: zwlr_output_head_v1::Request,
        _data: &HeadData,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        // Only to release it
    }
}

impl Dispatch<ZwlrOutputModeV1, ModeData> for Aurora {
    fn request(
        _state: &mut Self,
        _client: &Client,
        _resource: &ZwlrOutputModeV1,
        _request: zwlr_output_mode_v1::Request,
        _data: &ModeData,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        // Only to release it
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, ConfigurationData> for Aurora {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: zwlr_output_configuration_v1::Request,
        data: &ConfigurationData,
        _display: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_v1::{Error, Request};
        if let Request::Destroy = request {
            return;
        }
        let mut pending = data.pending.lock().unwrap();
        if pending.used {
            resource.post_error(Error::AlreadyUsed, "the configuration was already used");
            return;
        }
        let test = match request {
            Request::EnableHead { id, head } => {
                let name = head.data::<HeadData>().unwrap().0.clone();
                data_init.init(
                    id,
                    ConfigurationHeadData {
                        configuration: resource.clone(),
                        head: name.clone(),
                    },
                );
                pending.add(resource, name, Some(HeadChanges::default()));
                return;
            }
            Request::DisableHead { head } => {
                let name = head.data::<HeadData>().unwrap().0.clone();
                pending.add(resource, name, None);
                return;
            }
            Request::Apply => false,
            Request::Test => true,
            _ => return,
        };
        pending.used = true;
        // Something may have changed that clients have not heard of yet
        state.sync_output_management();
        if data.serial != state.output_management.serial {
            resource.cancelled();
            return;
        }
        let screens: Vec<_> = state
            .screens
            .iter()
            .map(|screen| (ScreenState::of(screen), screen.output.preferred_mode()))
            .collect();
        if let Some((missing, _)) = screens
            .iter()
            .find(|(screen, _)| !pending.heads.iter().any(|(name, _)| *name == screen.name))
        {
            resource.post_error(
                Error::UnconfiguredHead,
                format!("{} was not configured", missing.name),
            );
            return;
        }
        match wanted_states(&screens, &pending.heads) {
            Ok(states) => state.output_management.requests.push(ScreensRequest {
                states,
                test,
                resource: resource.clone(),
            }),
            Err(error) => {
                if !test {
                    eprintln!("Not setting the screens up as asked: {error}");
                }
                resource.failed();
            }
        }
    }
}

impl Pending {
    fn add(
        &mut self,
        resource: &ZwlrOutputConfigurationV1,
        name: String,
        changes: Option<HeadChanges>,
    ) {
        if self.heads.iter().any(|(other, _)| *other == name) {
            resource.post_error(
                zwlr_output_configuration_v1::Error::AlreadyConfiguredHead,
                format!("{name} was configured twice"),
            );
            return;
        }
        self.heads.push((name, changes));
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, ConfigurationHeadData> for Aurora {
    fn request(
        _state: &mut Self,
        _client: &Client,
        resource: &ZwlrOutputConfigurationHeadV1,
        request: zwlr_output_configuration_head_v1::Request,
        data: &ConfigurationHeadData,
        _display: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        use zwlr_output_configuration_head_v1::{Error, Request};
        /// Sets something that can only be set once
        fn set<T>(resource: &ZwlrOutputConfigurationHeadV1, property: &mut Option<T>, value: T) {
            if property.replace(value).is_some() {
                resource.post_error(Error::AlreadySet, "the property was already set");
            }
        }

        let Some(configuration) = data.configuration.data::<ConfigurationData>() else {
            return;
        };
        let mut pending = configuration.pending.lock().unwrap();
        if pending.used {
            return;
        }
        let Some(changes) = pending
            .heads
            .iter_mut()
            .find(|(name, _)| *name == data.head)
            .and_then(|(_, changes)| changes.as_mut())
        else {
            return;
        };
        match request {
            Request::SetMode { mode } => {
                let known = mode.data::<ModeData>().unwrap();
                if known.head != data.head {
                    resource.post_error(Error::InvalidMode, "the mode is of another head");
                    return;
                }
                set(resource, &mut changes.mode, known.mode);
            }
            Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                if width <= 0 || height <= 0 || refresh < 0 {
                    resource.post_error(Error::InvalidCustomMode, "the mode has no size");
                    return;
                }
                let mode = Mode {
                    size: (width, height).into(),
                    refresh: if refresh == 0 {
                        DEFAULT_REFRESH
                    } else {
                        refresh
                    },
                };
                set(resource, &mut changes.mode, mode);
            }
            Request::SetPosition { x, y } => {
                set(resource, &mut changes.position, (x, y).into());
            }
            Request::SetTransform { transform } => match transform {
                WEnum::Value(transform) => {
                    set(resource, &mut changes.transform, transform.into());
                }
                WEnum::Unknown(_) => {
                    resource.post_error(Error::InvalidTransform, "unknown transform");
                }
            },
            Request::SetScale { scale } => {
                if scale <= 0.0 {
                    resource.post_error(Error::InvalidScale, "the scale is not positive");
                    return;
                }
                set(resource, &mut changes.scale, scale);
            }
            Request::SetAdaptiveSync { state } => match state {
                WEnum::Value(state) => {
                    let wanted = state == AdaptiveSyncState::Enabled;
                    set(resource, &mut changes.adaptive_sync, wanted);
                }
                WEnum::Unknown(_) => {
                    resource.post_error(Error::InvalidAdaptiveSyncState, "unknown state");
                }
            },
            _ => {}
        }
    }
}
