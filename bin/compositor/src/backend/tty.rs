// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backend of a console: Fluo drives the screens of a GPU with KMS, renders with
//! GLES on GBM, and reads input with libinput, from devices that logind opens
//! for its login session. See docs/architecture/tty-backend.md.

mod outputs;
mod pointers;
mod session;

use std::{
    error::Error,
    os::unix::net::UnixStream,
    path::Path,
    time::{Duration, Instant},
};

use fluo_backlight::SYSFS_BACKLIGHT;
use fluo_logind::{
    What,
    brightness::Writer,
    controller::{Event as Logind, PauseKind, device_numbers},
    power::Action,
};
use fluo_xdg::base_dirs;
use rustix::fs::OFlags;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use smithay::{
    backend::{
        allocator::{
            Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmEvent, DrmNode, NodeType,
            compositor::FrameFlags,
            exporter::gbm::GbmFramebufferExporter,
            output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements},
        },
        egl::{EGLContext, EGLDisplay},
        input::InputEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::gles::GlesRenderer,
        session::Session,
        udev::{UdevBackend, UdevEvent, all_gpus, primary_gpu},
    },
    output::{Mode, Output},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode as PollMode, PostAction, RegistrationToken,
            channel::Event as Channel,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{self, crtc},
        input::{Libinput, event::switch::Switch},
        wayland_server::Display,
    },
    utils::{DeviceFd, Scale},
};

use self::{
    outputs::{ConnectorInfo, assign_crtcs, choose_connectors, choose_mode, docked, scan},
    pointers::Devices,
    session::LogindSession,
};
use crate::{
    backlight::{self, Backlight},
    cursor::Cursors,
    handlers::ScreenBackend,
    idle::{Stage, Watched},
    input::{BackendRequest, Positions, PowerKey},
    keybindings,
    logind::{self, Outcome, Request},
    outputs::{Screen, ScreenState},
    peripherals::{self, PointerSettings},
    power::{self, Act, Policy, PowerPress, SUSPEND_RETRY, Settings},
    ready::Ready,
    render::OutputElement,
    runtime::{self, Runtime},
    setups::Setups,
    shell::{self, Role},
    state::Aurora,
};

/// Where the setups of the screens are, in the user's state directory.
const SETUPS_FILE: &str = "fluo/screens.yaml";

/// The formats of the buffers the screen shows, in order of preference.
const SCANOUT_FORMATS: [Fourcc; 2] = [Fourcc::Xrgb8888, Fourcc::Argb8888];

type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;
type Outputs = DrmOutputManager<Allocator, Exporter, (), DrmDeviceFd>;
type Scanout = DrmOutput<Allocator, Exporter, (), DrmDeviceFd>;
type Elements = DrmOutputRenderElements<GlesRenderer, OutputElement>;

/// Where the frame of a screen is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frame {
    /// Nothing is waiting for the screen.
    Idle,
    /// Queued, and shown at the next vblank.
    Queued,
    /// Queued, and something changed since.
    QueuedAndDirty,
}

/// What the settings say to do with the power keys, the lid switch and a user
/// who stays away
struct Power {
    /// The keys and the lid, taken from logind, which acts on them itself
    /// without this
    keys: Option<logind::Keys>,
    settings: Settings,
    policy: Policy,
}

/// A power button that is down, when holding it down does something else.
struct HeldPowerKey {
    /// Ends the wait, and does that
    timer: RegistrationToken,
    /// What releasing it before does
    short: Option<Act>,
}

/// A screen Fluo drives.
struct Driven {
    crtc: crtc::Handle,
    mode: control::Mode,
    output: Output,
    scanout: Scanout,
    frame: Frame,
    /// Tells clients to draw again after a frame that showed nothing new.
    frame_callbacks: Option<RegistrationToken>,
}

pub(crate) struct Tty {
    session: LogindSession,
    libinput: Libinput,
    /// What libinput found, to set up as the settings say
    devices: Devices,
    node: DrmNode,
    outputs: Outputs,
    renderer: GlesRenderer,
    /// The screens that are plugged in, the most important first
    plugged: Vec<ConnectorInfo>,
    /// The ones that are on, in the same order
    driven: Vec<Driven>,
    /// The ones that could not be turned on, by name
    failed: Vec<String>,
    /// Set while another session has the GPU.
    paused: bool,
    cursors: Cursors,
    /// The backlight of the main screen, which is restored when this goes
    backlight: Backlight,
    /// Asks logind for what it takes its hands for
    logind: Option<logind::Caller>,
    /// None when the settings cannot be read
    power: Option<Power>,
    role: Role,
    /// The screens are off, because the user is away
    blanked: bool,
    power_key: Option<HeldPowerKey>,
    /// Whether the lid is closed, as the last event told
    lid_closed: bool,
    /// Whether the lid is closed with another screen on
    docked: bool,
    /// Set while libinput adds a lid switch, which reports a closed lid
    /// without anyone closing it
    lid_added: bool,
    handle: LoopHandle<'static, Runtime<Tty>>,
    start: Instant,
}

pub(crate) fn run(mut ready: Ready, role: Role) -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::<Runtime<Tty>>::try_new()?;
    let handle = event_loop.handle();
    let display = Display::new()?;
    let display_handle = display.handle();
    let mut aurora = Aurora::new(&display_handle)?;

    let (mut session, logind_events) = LogindSession::new()?;
    let seat = session.seat();
    let controller = session.controller();
    println!(
        "Controlling login session {} on {seat}, console {}",
        controller.id(),
        controller.vtnr()
    );
    // A session in the background gets a GPU that cannot be used yet
    if !session.is_active() {
        return Err(format!(
            "the login session {} is in the background of {seat}: switch to its console \
             (tty{}) first",
            controller.id(),
            controller.vtnr()
        )
        .into());
    }
    let mut gpus = all_gpus(&seat)?;
    let path = primary_gpu(&seat)?
        .or_else(|| gpus.first().cloned())
        .ok_or_else(|| format!("{seat} has no GPU"))?;
    gpus.retain(|other| *other != path);
    for other in gpus {
        println!("Leaving {} alone: Fluo drives one GPU", other.display());
    }
    let node = DrmNode::from_path(&path)?;
    let fd = session
        .open(
            &path,
            OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
        )
        .map_err(|error| {
            if error.is_busy() {
                format!(
                    "could not open {}: another program holds the GPU. A console that draws \
                     with it, such as kmscon, or a display server keeps it: start Fluo on a \
                     console that does not, such as a getty, or from a display manager",
                    path.display()
                )
            } else {
                format!("could not open {}: {error}", path.display())
            }
        })?;
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (drm, drm_events) = DrmDevice::new(fd.clone(), true)?;
    let gbm = GbmDevice::new(fd)?;
    // SAFETY: the GBM device is the native display, and EGL keeps it alive
    let egl = unsafe { EGLDisplay::new(gbm.clone())? };
    let context = EGLContext::new(&egl)?;
    let renderer_formats = context.dmabuf_render_formats().iter().copied();
    let outputs = DrmOutputManager::new(
        drm,
        GbmAllocator::new(
            gbm.clone(),
            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
        ),
        GbmFramebufferExporter::new(gbm.clone(), Some(node)),
        Some(gbm),
        SCANOUT_FORMATS,
        renderer_formats,
    );
    // SAFETY: the context is only used on this thread
    let renderer = unsafe { GlesRenderer::new(context)? };
    let render_node = node
        .node_with_type(NodeType::Render)
        .and_then(Result::ok)
        .unwrap_or(node);
    aurora.create_dmabuf_global(&renderer, Some(render_node));

    let mut libinput = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| format!("libinput could not use {seat}"))?;
    let brightness = Writer::new(
        session.controller().connection(),
        Some(session.controller().path().clone()),
    )
    .inspect_err(|error| eprintln!("Could not set the backlight through logind: {error}"))
    .ok()
    .map(|writer| {
        Box::new(move |name: &str, raw| {
            writer
                .set_backlight(name, raw)
                .map_err(|error| error.to_string())
        }) as backlight::Write
    });
    // Only here: nested, the keys, the lid and idling belong to the host
    // desktop
    let connection = session.controller().connection().inner().clone();
    let (caller, outcomes) = match logind::Caller::start(&connection, session.controller().path()) {
        Ok((caller, outcomes)) => (Some(caller), Some(outcomes)),
        Err(error) => {
            eprintln!("Could not ask anything of logind: {error}");
            (None, None)
        }
    };
    let blocked_changes = logind::watch_blocked(&connection)
        .inspect_err(|error| eprintln!("Could not follow logind's inhibitors: {error}"))
        .ok();
    // Without the settings Fluo would not know what to do with the keys and the
    // lid, so it leaves them to logind
    let (power, settings_changes) = match Settings::load() {
        Ok((settings, policy, changes)) => {
            let keys = logind::Keys::take(&connection)
                .inspect_err(|error| {
                    eprintln!(
                        "Could not take the power keys and the lid switch from logind, which \
                         keeps handling them: {error}"
                    )
                })
                .ok()
                .filter(|_| caller.is_some());
            let power = Power {
                keys,
                settings,
                policy,
            };
            (Some(power), Some(changes))
        }
        Err(error) => {
            eprintln!(
                "logind keeps handling the power keys and the lid switch, and nothing happens \
                 when idle, as the power settings could not be read: {error}"
            );
            (None, None)
        }
    };

    // Only here too: nested, mice and touchpads belong to the host desktop
    let (devices, pointer_changes) = match PointerSettings::load() {
        Ok((settings, pointers, changes)) => {
            (Devices::new(Some(pointers)), Some((settings, changes)))
        }
        Err(error) => {
            eprintln!(
                "Mice and touchpads keep libinput's defaults, as their settings could not \
                 be read: {error}"
            );
            (Devices::new(None), None)
        }
    };

    let mut tty = Tty {
        paused: !session.is_active(),
        session,
        libinput: libinput.clone(),
        devices,
        node,
        outputs,
        renderer,
        plugged: Vec::new(),
        driven: Vec::new(),
        failed: Vec::new(),
        cursors: Cursors::from_env(),
        backlight: Backlight::new(SYSFS_BACKLIGHT, brightness),
        logind: caller,
        power,
        role,
        blanked: false,
        power_key: None,
        lid_closed: false,
        docked: false,
        lid_added: false,
        handle: handle.clone(),
        start: Instant::now(),
    };
    match base_dirs::state_home() {
        Some(state) => aurora.setups = Setups::load(state.join(SETUPS_FILE)),
        None => eprintln!("How the screens are set up will not be saved: there is no home"),
    }
    tty.update_outputs(&mut aurora);
    tty.apply_idle_stages(&mut aurora);

    let socket_name = runtime::register_wayland(&event_loop, &display)?;
    keybindings::watch(&handle, &mut aurora);
    peripherals::watch_keyboard(&handle, &mut aurora);
    let runtime = Runtime::new(tty, display, aurora);
    let signal = event_loop.get_signal();

    handle.insert_source(drm_events, |event, _, runtime| match event {
        DrmEvent::VBlank(crtc) => vblank(runtime, crtc),
        DrmEvent::Error(error) => eprintln!("DRM error: {error}"),
    })?;
    handle.insert_source(LibinputInputBackend::new(libinput), |event, _, runtime| {
        input(runtime, event)
    })?;
    handle.insert_source(UdevBackend::new(&seat)?, move |event, _, runtime| {
        udev(runtime, event, &signal)
    })?;
    if let Some(outcomes) = outcomes {
        handle.insert_source(outcomes, |event, _, runtime| {
            if let Channel::Msg(Outcome {
                request,
                result: Err(error),
            }) = event
            {
                eprintln!("logind could not {}: {error}", request.name());
                // The user is still away, and no input will ask again
                if request == Request::IdleSuspend {
                    runtime.aurora.idle.tracker.retry(
                        &Watched::Stage(Stage::Suspend),
                        SUSPEND_RETRY,
                        Instant::now(),
                    );
                }
            }
        })?;
    }
    if let Some(changes) = settings_changes {
        handle.insert_source(changes, |event, _, runtime| {
            let Runtime {
                backend: tty,
                aurora,
                ..
            } = runtime;
            if let Channel::Msg(()) = event
                && let Some(power) = &mut tty.power
            {
                match power.settings.read() {
                    Ok(policy) if policy != power.policy => {
                        power.policy = policy;
                        tty.apply_idle_stages(aurora);
                    }
                    Ok(_) => {}
                    Err(error) => eprintln!("Keeping the power settings as they were: {error}"),
                }
            }
        })?;
    }
    if let Some(changes) = blocked_changes {
        handle.insert_source(changes, |event, _, runtime| {
            if let Channel::Msg(blocked) = event {
                runtime.aurora.idle.blocked = blocked;
            }
        })?;
    }
    if let Some((settings, changes)) = pointer_changes {
        handle.insert_source(changes, move |event, _, runtime| {
            if let Channel::Msg(()) = event {
                match settings.read() {
                    Ok(pointers) => runtime.backend.devices.apply(pointers),
                    Err(error) => {
                        eprintln!("Keeping the mouse and touchpad settings as they were: {error}")
                    }
                }
            }
        })?;
    }
    // The session ends the compositor with a signal, which would leave a
    // dimmed screen dim
    restore_backlight_on_signals(&handle)?;
    handle.insert_source(logind_events, |event, _, runtime| {
        if let Channel::Msg(event) = event {
            logind(runtime, event);
        }
    })?;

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
        |runtime: &mut Runtime<Tty>| runtime.aurora.is_locked(),
        runtime::stop,
    )?;
    runtime::run(event_loop, runtime, fulfil, render)
}

/// Restores the backlight when a signal ends the compositor, which then ends
/// as the signal would have ended it
fn restore_backlight_on_signals(
    handle: &LoopHandle<'static, Runtime<Tty>>,
) -> Result<(), Box<dyn Error>> {
    for signal in [SIGTERM, SIGINT, SIGHUP] {
        let (reader, writer) = UnixStream::pair()?;
        signal_hook::low_level::pipe::register(signal, writer)?;
        let source = Generic::new(reader, Interest::READ, PollMode::Level);
        handle.insert_source(source, move |_, _, runtime| {
            runtime.backend.backlight.restore();
            signal_hook::low_level::emulate_default_handler(signal)?;
            Ok(PostAction::Remove)
        })?;
    }
    Ok(())
}

/// Does what the compositor asked for
fn fulfil(runtime: &mut Runtime<Tty>) {
    for request in std::mem::take(&mut runtime.aurora.backend_requests) {
        runtime.backend.fulfil(&mut runtime.aurora, request);
        runtime.redraw = true;
    }
    runtime.aurora.fulfil_screen_requests(&mut runtime.backend);
}

impl ScreenBackend for Tty {
    fn test_screens(&self, _: &Aurora, states: &[ScreenState]) -> Result<(), String> {
        if self.paused {
            return Err("another session has the screens".into());
        }
        for (connector, crtc) in self.crtcs(states) {
            let name = &connector.name;
            let mode = states
                .iter()
                .find(|state| state.name == *name)
                .and_then(|state| state.mode);
            if mode.and_then(|mode| connector.find_mode(mode)).is_none() {
                return Err(format!("{name} lacks the mode"));
            }
            if crtc.is_none() {
                return Err(format!("the GPU cannot drive {name} too"));
            }
        }
        Ok(())
    }

    fn follow_screens(&mut self, aurora: &mut Aurora) -> Result<(), String> {
        // Setting them up turns them on, which is the user being there
        aurora.idle_activity(Instant::now());
        self.set_blanked(aurora, false);
        // The user chose which ones are on
        self.failed.clear();
        let failed = self.drive_screens(aurora);
        for (name, _) in &failed {
            self.give_up_on(aurora, name);
        }
        self.finish_layout(aurora);
        let Some((name, error)) = failed.first() else {
            return Ok(());
        };
        Err(format!("{name}: {error}"))
    }
}

impl Tty {
    /// Looks at the screens again, and drives the ones that are plugged in.
    fn update_outputs(&mut self, aurora: &mut Aurora) {
        let connectors = match scan(self.outputs.device()) {
            Ok(connectors) => connectors,
            Err(error) => {
                eprintln!("Could not list the screens: {error}");
                return;
            }
        };
        // Unplugging the other screens behind a closed lid leaves only the
        // panel, and nobody to look at it
        let undocked = std::mem::replace(&mut self.docked, docked(&connectors, self.lid_closed))
            && !self.docked;
        if undocked {
            self.lid_closed_request(false, false);
        }
        let plugged: Vec<_> = choose_connectors(&connectors, self.lid_closed)
            .into_iter()
            .cloned()
            .collect();
        if plugged.is_empty() {
            println!("No screen is plugged in");
        }
        let mut unplugged = false;
        for old in std::mem::take(&mut self.plugged) {
            if !plugged.iter().any(|new| new.is_same_monitor(&old)) {
                self.stop_driving(&old.name);
                aurora.screens.remove(&aurora.display, &old.name);
                unplugged = true;
            }
        }
        let mut plugged_in = Vec::new();
        for (index, connector) in plugged.iter().enumerate() {
            if aurora.screens.find(&connector.name).is_none()
                && let Some(screen) = new_screen(connector)
            {
                aurora.screens.insert(index, screen);
                plugged_in.push(connector.name.clone());
            }
        }
        let names: Vec<_> = plugged
            .iter()
            .map(|connector| connector.name.as_str())
            .collect();
        aurora.screens.sort_by_names(&names);
        self.plugged = plugged;

        // What was in the way before may be gone
        for name in std::mem::take(&mut self.failed) {
            if let Some(screen) = aurora.screens.find_mut(&name) {
                screen.enabled = true;
            }
        }
        let before = aurora.screens.states();
        // Otherwise they stay as the user has them now
        let recalled = if unplugged || !plugged_in.is_empty() {
            self.recall(aurora, &plugged_in)
        } else {
            Vec::new()
        };
        aurora.screens.set_states(&recalled);
        aurora.screens.ensure_one_is_on();
        let mut failed = self.drive_screens(aurora);
        if !failed.is_empty() && !recalled.is_empty() {
            for (name, error) in &failed {
                eprintln!("Could not set {name} up as it was the last time: {error}");
            }
            aurora.screens.set_states(&before);
            aurora.screens.ensure_one_is_on();
            failed = self.drive_screens(aurora);
        }
        for (name, error) in failed {
            eprintln!("Could not drive {name}: {error}");
            self.give_up_on(aurora, &name);
        }
        self.finish_layout(aurora);
    }

    /// How the screens were set up the last time, in modes that they have. One
    /// that lacks its mode, such as behind another cable, keeps the current.
    fn recall(&self, aurora: &Aurora, plugged_in: &[String]) -> Vec<ScreenState> {
        let mut states = aurora.setups.recall(&aurora.screens, plugged_in);
        for state in &mut states {
            let connector = self
                .plugged
                .iter()
                .find(|connector| connector.name == state.name);
            state.mode = state
                .mode
                .filter(|mode| connector.is_some_and(|known| known.find_mode(*mode).is_some()));
        }
        states
    }

    /// Counts a screen that could not be turned on as off, until something
    /// changes about the screens.
    fn give_up_on(&mut self, aurora: &mut Aurora, name: &str) {
        if let Some(screen) = aurora.screens.find_mut(name) {
            screen.enabled = false;
        }
        self.failed.push(name.to_owned());
    }

    /// Makes the desktop follow the screens that are driven.
    fn finish_layout(&mut self, aurora: &mut Aurora) {
        aurora.layout_screens();
        let main = self
            .built_in_screen()
            .or(self.driven.first())
            .map(|driven| driven.output.name());
        self.backlight.choose(main.as_deref());
    }

    /// The panel of a laptop or tablet, while it is on
    fn built_in_screen(&self) -> Option<&Driven> {
        self.driven.iter().find(|driven| {
            let name = driven.output.name();
            self.plugged
                .iter()
                .any(|connector| connector.built_in() && connector.name == name)
        })
    }

    /// The CRTC for each screen that is on, or nothing when there is none left
    fn crtcs(&self, screens: &[ScreenState]) -> Vec<(ConnectorInfo, Option<crtc::Handle>)> {
        let on: Vec<_> = self
            .plugged
            .iter()
            .filter(|connector| {
                screens
                    .iter()
                    .any(|screen| screen.enabled && screen.name == connector.name)
            })
            .collect();
        let crtcs: Vec<_> = on
            .iter()
            .map(|connector| {
                let driven = self.driven(&connector.name);
                (&connector.crtcs[..], driven.map(|driven| driven.crtc))
            })
            .collect();
        let assigned = assign_crtcs(&crtcs);
        on.into_iter().cloned().zip(assigned).collect()
    }

    fn driven(&self, name: &str) -> Option<&Driven> {
        self.driven
            .iter()
            .find(|driven| driven.output.name() == name)
    }

    /// Drives the screens that are on, in the mode of their output, and
    /// nothing else. Returns the ones that it could not.
    fn drive_screens(&mut self, aurora: &Aurora) -> Vec<(String, Box<dyn Error>)> {
        let wanted = self.crtcs(&aurora.screens.states());
        // First, because the others may need what they use
        let unwanted: Vec<_> = self
            .driven
            .iter()
            .filter(|driven| {
                let name = driven.output.name();
                !wanted
                    .iter()
                    .any(|(connector, crtc)| connector.name == name && *crtc == Some(driven.crtc))
            })
            .map(|driven| driven.output.name())
            .collect();
        for name in unwanted {
            self.stop_driving(&name);
        }
        let mut failed = Vec::new();
        for (connector, crtc) in wanted {
            let Some(screen) = aurora.screens.find(&connector.name) else {
                continue;
            };
            let output = screen.output.clone();
            let result = match crtc {
                Some(crtc) => self.drive(aurora, &connector, crtc, &output),
                None => Err("the GPU cannot drive any more screens".into()),
            };
            if let Err(error) = result {
                self.stop_driving(&connector.name);
                failed.push((connector.name, error));
            }
        }
        // As the user sees them
        self.driven.sort_by_key(|driven| {
            let name = driven.output.name();
            self.plugged
                .iter()
                .position(|connector| connector.name == name)
        });
        failed
    }

    /// What the screens show now. The GPU may need to draw it again to make
    /// room for a change to one of them, which would show black instead.
    fn shown_elements(&mut self, aurora: &Aurora) -> Elements {
        let mut elements = Elements::default();
        for driven in &self.driven {
            let scale = Scale::from(driven.output.current_scale().fractional_scale());
            elements.add_output(
                &driven.crtc,
                aurora.clear_color().into(),
                aurora.output_elements(&mut self.renderer, &driven.output, scale),
            );
        }
        elements
    }

    /// Drives a screen in the mode of its output, if it is not already.
    fn drive(
        &mut self,
        aurora: &Aurora,
        connector: &ConnectorInfo,
        crtc: crtc::Handle,
        output: &Output,
    ) -> Result<(), Box<dyn Error>> {
        let shown = output.current_mode().ok_or("it has no modes")?;
        let mode = connector.find_mode(shown).ok_or("it lacks the mode")?;
        let current = self
            .driven
            .iter()
            .position(|driven| driven.output == *output);
        if current.is_some_and(|index| self.driven[index].mode == mode) {
            return Ok(());
        }
        let elements = self.shown_elements(aurora);
        match current {
            Some(index) => {
                let driven = &mut self.driven[index];
                driven
                    .scanout
                    .use_mode(mode, &mut self.renderer, &elements)?;
                driven.scanout.reset_buffers();
                driven.mode = mode;
                // The frame in flight still ends with a vblank, and the next
                // one sets the mode
                if driven.frame != Frame::Idle {
                    driven.frame = Frame::QueuedAndDirty;
                }
            }
            None => {
                let scanout = self.outputs.initialize_output::<_, OutputElement>(
                    crtc,
                    mode,
                    &[connector.handle],
                    output,
                    None,
                    &mut self.renderer,
                    &elements,
                )?;
                self.driven.push(Driven {
                    crtc,
                    mode,
                    output: output.clone(),
                    scanout,
                    frame: Frame::Idle,
                    frame_callbacks: None,
                });
            }
        }
        println!(
            "Driving {} at {}x{}@{}",
            connector.name,
            shown.size.w,
            shown.size.h,
            mode.vrefresh()
        );
        Ok(())
    }

    fn stop_driving(&mut self, name: &str) {
        let Some(index) = self
            .driven
            .iter()
            .position(|driven| driven.output.name() == name)
        else {
            return;
        };
        println!("Not driving {name} anymore");
        let driven = self.driven.remove(index);
        if let Some(token) = driven.frame_callbacks {
            self.handle.remove(token);
        }
    }

    /// Forgets the frames in flight, and the clients waiting for them.
    fn forget_frames(&mut self) {
        for driven in &mut self.driven {
            driven.frame = Frame::Idle;
            if let Some(token) = driven.frame_callbacks.take() {
                self.handle.remove(token);
            }
        }
    }

    /// The output that a touchscreen is part of: the built-in panel, or else
    /// the first one.
    fn touch_output(&self) -> Option<Output> {
        self.built_in_screen()
            .or(self.driven.first())
            .map(|driven| driven.output.clone())
    }

    fn fulfil(&mut self, aurora: &mut Aurora, request: BackendRequest) {
        match request {
            BackendRequest::SwitchVt(vt) => {
                if let Err(error) = self.session.change_vt(vt) {
                    eprintln!("Could not switch to console {vt}: {error}");
                }
            }
            // Without the inhibitors, logind acts on the keys itself
            BackendRequest::PowerKey(PowerKey::Power) => self.power_pressed(aurora),
            BackendRequest::PowerKey(key) => {
                let act = self.keys_policy().and_then(|policy| policy.key(key));
                self.act(aurora, act);
            }
            BackendRequest::PowerKeyReleased(PowerKey::Power) => self.power_released(aurora),
            BackendRequest::PowerKeyReleased(_) => {}
            BackendRequest::Lid { closed } => {
                self.lid_closed = closed;
                // Turns the panel off or on, and moves the windows. Another
                // session has the GPU now: coming back looks at the screens.
                if !self.paused {
                    self.update_outputs(aurora);
                }
                if closed {
                    self.lid_closed_request(self.docked, self.lid_added);
                }
            }
            BackendRequest::Brightness(step) => {
                if let Some(percent) = self.backlight.step(step) {
                    aurora.send_brightness(percent);
                }
            }
            BackendRequest::Idle { stage, idle } => self.idle_stage(aurora, stage, idle),
        }
    }

    /// What the keys and the lid do, when Fluo handles them
    fn keys_policy(&self) -> Option<&Policy> {
        let power = self.power.as_ref().filter(|power| power.keys.is_some())?;
        Some(&power.policy)
    }

    /// Starts counting how long the user is away, from now
    fn apply_idle_stages(&mut self, aurora: &mut Aurora) {
        let stages = match &self.power {
            Some(power) if !self.paused => power.policy.stages(self.role == Role::Session),
            _ => Vec::new(),
        };
        aurora.set_idle_stages(&stages, Instant::now());
    }

    /// The user stayed away long enough for `stage`, or came back
    fn idle_stage(&mut self, aurora: &mut Aurora, stage: Stage, idle: bool) {
        match stage {
            // A session in the background says for itself that it is idle
            Stage::Hint => self.perform(Some(Request::IdleHint(idle || self.paused))),
            Stage::Dim if idle => self.dim(),
            Stage::Dim => self.backlight.restore(),
            Stage::Blank => self.set_blanked(aurora, idle),
            Stage::Lock if idle && !aurora.is_locked() => self.perform(Some(Request::LockSession)),
            Stage::Suspend if idle => self.idle_suspend(aurora),
            Stage::Lock | Stage::Suspend => {}
        }
    }

    /// Lowers the backlight of a user who is away, shortly before blanking
    fn dim(&mut self) {
        if let Some(power) = &self.power
            && !self.paused
        {
            self.backlight.dim(power.policy.dim_brightness());
        }
    }

    /// Suspends a user who is away, or waits to ask again
    fn idle_suspend(&mut self, aurora: &mut Aurora) {
        let Some(power) = &self.power else {
            return;
        };
        let now = Instant::now();
        let asked = power.policy.idle_suspend(
            power::on_ac(Path::new(power::POWER_SUPPLY)),
            aurora.idle.tracker.idle_for(now),
            aurora.idle.blocked.contains(What::SLEEP),
        );
        match asked {
            Ok(()) => self.perform(Some(Request::IdleSuspend)),
            Err(wait) => aurora.idle.tracker.retry(
                &Watched::Stage(Stage::Suspend),
                wait.min(SUSPEND_RETRY),
                now,
            ),
        }
    }

    /// Turns the screens off, or on again
    fn set_blanked(&mut self, aurora: &mut Aurora, blanked: bool) {
        if self.blanked == blanked {
            return;
        }
        self.blanked = blanked;
        // Another session has the screen: coming back draws on it
        if self.paused {
            return;
        }
        if !blanked {
            self.restart_frames();
            return;
        }
        for driven in &self.driven {
            if let Err(error) = driven
                .scanout
                .with_compositor(|compositor| compositor.clear())
            {
                eprintln!("Could not blank {}: {error}", driven.output.name());
                // It still shows the session, so a lock has to draw over it
                self.blanked = false;
            }
        }
        self.forget_frames();
        if !self.blanked {
            // All of them or none
            self.restart_frames();
            return;
        }
        // Nothing of the session can be seen
        aurora.confirm_lock();
    }

    /// Asks logind for something
    fn perform(&self, request: Option<Request>) {
        if let (Some(logind), Some(request)) = (&self.logind, request) {
            logind.perform(request);
        }
    }

    /// Does what a key does.
    fn act(&mut self, aurora: &mut Aurora, act: Option<Act>) {
        match act {
            Some(Act::Logind(request)) => self.perform(Some(request)),
            Some(Act::PowerMenu) => self.show_power_menu(aurora),
            None => {}
        }
    }

    /// Asks the shell to show the power choices. A key press must always do
    /// something, so without a shell that does, the system suspends.
    fn show_power_menu(&mut self, aurora: &mut Aurora) {
        if self.keys_policy().is_none() {
            return;
        }
        let Some(serial) = aurora.show_power_menu() else {
            println!("The shell cannot show the power menu: suspending");
            self.perform(Some(Request::Power(Action::Suspend)));
            return;
        };
        let wait = self.handle.insert_source(
            Timer::from_duration(power::POWER_MENU_TIMEOUT),
            move |_, _, runtime| {
                if runtime.aurora.power_menu_pending(serial) {
                    eprintln!("The shell did not show the power menu: suspending");
                    runtime
                        .backend
                        .perform(Some(Request::Power(Action::Suspend)));
                }
                TimeoutAction::Drop
            },
        );
        if let Err(error) = wait {
            eprintln!("Could not wait for the shell to show the power menu: {error}");
        }
    }

    /// The power button went down: it acts, or waits to see for how long.
    fn power_pressed(&mut self, aurora: &mut Aurora) {
        let Some(policy) = self.keys_policy() else {
            return;
        };
        let (short, long) = match policy.power_pressed() {
            PowerPress::Now(act) => {
                self.act(aurora, act);
                return;
            }
            PowerPress::Wait { short, long } => (short, long),
        };
        // The other power button key, pressed too
        self.release_power_key();
        let timer = self.handle.insert_source(
            Timer::from_duration(power::LONG_PRESS),
            move |_, _, runtime| {
                let tty = &mut runtime.backend;
                tty.power_key = None;
                tty.perform(Some(long));
                TimeoutAction::Drop
            },
        );
        match timer {
            Ok(timer) => self.power_key = Some(HeldPowerKey { timer, short }),
            Err(error) => {
                eprintln!("Could not wait for a long press of the power button: {error}");
                self.act(aurora, short);
            }
        }
    }

    /// The power button came up: a short press, unless it was held long
    /// enough already.
    fn power_released(&mut self, aurora: &mut Aurora) {
        let short = self.release_power_key();
        self.act(aurora, short);
    }

    /// Stops waiting for a long press, and tells what a short one does.
    fn release_power_key(&mut self) -> Option<Act> {
        let held = self.power_key.take()?;
        self.handle.remove(held.timer);
        held.short
    }

    /// Does what the settings say a closed lid does. Without the inhibitor,
    /// logind does it.
    fn lid_closed_request(&self, docked: bool, at_startup: bool) {
        let Some(policy) = self.keys_policy() else {
            return;
        };
        let on_ac = power::on_ac(Path::new(power::POWER_SUPPLY));
        self.perform(policy.lid_closed(docked, at_startup, on_ac));
    }

    /// Whether logind means this device by its numbers.
    fn is_gpu(&self, major: u32, minor: u32) -> bool {
        device_numbers(self.node.dev_id()) == (major, minor)
    }

    /// Another session has the GPU: stop using it.
    fn pause(&mut self, aurora: &mut Aurora) {
        if self.paused {
            return;
        }
        self.paused = true;
        self.outputs.pause();
        // The other session gets the screen as the user left it, if logind
        // still allows it; else coming back restores it
        self.backlight.restore();
        // Nobody is at this session: it does nothing about being left alone,
        // and does not keep the system from counting as idle
        self.apply_idle_stages(aurora);
        self.blanked = false;
        self.perform(Some(Request::IdleHint(true)));
        // The release goes to the other session, and is no short press
        self.release_power_key();
        // The key releases go to the other session
        aurora.release_all_keys(self.start.elapsed().as_millis() as u32);
        self.forget_frames();
    }

    /// The GPU is ours again. The screens may have changed meanwhile.
    fn resume(&mut self, aurora: &mut Aurora) {
        if !self.paused {
            return;
        }
        if let Err(error) = self.outputs.activate(false) {
            eprintln!("Could not use the GPU again: {error}");
            return;
        }
        self.paused = false;
        self.backlight.restore();
        self.restart_frames();
        self.update_outputs(aurora);
        aurora.idle_activity(Instant::now());
        self.apply_idle_stages(aurora);
        self.perform(Some(Request::IdleHint(false)));
    }

    /// After sleep, the screens may have lost what was set on them.
    fn woke_up(&mut self, aurora: &mut Aurora) {
        if self.paused {
            // Resuming does this already
            return;
        }
        for driven in &self.driven {
            driven.scanout.with_compositor(|compositor| {
                if let Err(error) = compositor.reset_state() {
                    eprintln!("Could not reset the screen: {error}");
                }
            });
        }
        self.restart_frames();
        self.update_outputs(aurora);
        // Waking the system is the user coming back
        aurora.idle_activity(Instant::now());
    }

    /// Forget the frames in flight, which no vblank will end.
    fn restart_frames(&mut self) {
        for driven in &mut self.driven {
            driven.scanout.reset_buffers();
            driven.frame = Frame::Idle;
        }
    }

    fn render(&mut self, aurora: &mut Aurora) -> Result<(), Box<dyn Error>> {
        aurora.import_dmabufs(&mut self.renderer);
        if self.paused {
            return Ok(());
        }
        if self.blanked {
            aurora.confirm_lock();
            return Ok(());
        }
        if self.driven.is_empty() {
            // Nothing of the session can be seen
            aurora.confirm_lock();
            return Ok(());
        }
        let time = self.start.elapsed();
        aurora.refresh_desktop(time);
        for index in 0..self.driven.len() {
            // One that fails must not keep the others from drawing
            if let Err(error) = self.render_screen(aurora, index, time) {
                let name = self.driven[index].output.name();
                eprintln!("Could not render on {name}: {error}");
            }
        }
        Ok(())
    }

    /// Draws a new frame on a screen, or asks the one in flight to be followed
    /// by another.
    fn render_screen(
        &mut self,
        aurora: &mut Aurora,
        index: usize,
        time: Duration,
    ) -> Result<(), Box<dyn Error>> {
        let driven = &mut self.driven[index];
        if driven.frame != Frame::Idle {
            driven.frame = Frame::QueuedAndDirty;
            return Ok(());
        }
        let output = &driven.output;
        let scale = Scale::from(output.current_scale().fractional_scale());
        let mut elements = aurora.cursor_elements(&mut self.renderer, output, &mut self.cursors);
        elements.extend(aurora.output_elements(&mut self.renderer, output, scale));
        let result = driven.scanout.render_frame(
            &mut self.renderer,
            &elements,
            aurora.clear_color(),
            FrameFlags::DEFAULT,
        )?;
        if result.is_empty {
            // Clients drawing the same thing again would only keep the CPU busy
            if driven.frame_callbacks.is_none() {
                let refresh =
                    Duration::from_secs_f64(1.0 / f64::from(driven.mode.vrefresh().max(1)));
                let output = output.clone();
                driven.frame_callbacks = self
                    .handle
                    .insert_source(Timer::from_duration(refresh), move |_, _, runtime| {
                        let Runtime {
                            backend: tty,
                            aurora,
                            ..
                        } = runtime;
                        if let Some(driven) =
                            tty.driven.iter_mut().find(|driven| driven.output == output)
                        {
                            driven.frame_callbacks = None;
                            aurora.send_frames(&driven.output, tty.start.elapsed());
                        }
                        TimeoutAction::Drop
                    })
                    .inspect_err(|error| eprintln!("Could not wait for the next frame: {error}"))
                    .ok();
            }
        } else {
            driven.scanout.queue_frame(())?;
            driven.frame = Frame::Queued;
            aurora.send_frames(&driven.output, time);
        }
        aurora.confirm_lock_on(&driven.output);
        Ok(())
    }
}

/// The screen for a monitor that was plugged in, in the mode it prefers.
fn new_screen(connector: &ConnectorInfo) -> Option<Screen> {
    let mode = Mode::from(choose_mode(&connector.modes)?);
    let monitor = connector.monitor();
    println!(
        "{} is {} {}",
        connector.name,
        monitor.make.as_deref().unwrap_or("an unknown"),
        monitor.model.as_deref().unwrap_or("screen")
    );
    let output = monitor.output(connector.name.clone());
    for other in &connector.modes {
        output.add_mode(Mode::from(*other));
    }
    output.set_preferred(mode);
    output.change_current_state(Some(mode), None, None, None);
    Some(Screen::new(output, monitor.serial))
}

/// Draws new frames on every screen.
fn render(runtime: &mut Runtime<Tty>) {
    let Runtime {
        backend: tty,
        aurora,
        ..
    } = runtime;
    if let Err(error) = tty.render(aurora) {
        eprintln!("Could not render: {error}");
    }
}

fn vblank(runtime: &mut Runtime<Tty>, crtc: crtc::Handle) {
    let Runtime {
        backend: tty,
        aurora,
        ..
    } = runtime;
    let Some(index) = tty.driven.iter().position(|driven| driven.crtc == crtc) else {
        return;
    };
    let driven = &mut tty.driven[index];
    if let Err(error) = driven.scanout.frame_submitted() {
        eprintln!("Could not finish the frame: {error}");
    }
    let dirty = driven.frame == Frame::QueuedAndDirty;
    driven.frame = Frame::Idle;
    if tty.paused || tty.blanked || !(dirty || aurora.is_animating()) {
        return;
    }
    aurora.import_dmabufs(&mut tty.renderer);
    let time = tty.start.elapsed();
    aurora.refresh_desktop(time);
    if let Err(error) = tty.render_screen(aurora, index, time) {
        eprintln!("Could not render: {error}");
    }
}

fn input(runtime: &mut Runtime<Tty>, event: InputEvent<LibinputInputBackend>) {
    if let InputEvent::DeviceRemoved { device } = &event {
        runtime.backend.devices.remove(device);
    }
    if let InputEvent::DeviceAdded { device } = &event {
        runtime.backend.devices.add(device.clone());
        // libinput reports a closed lid right after adding its switch, among
        // the events it already has: it ends with them
        if device.switch_has_switch(Switch::Lid) == Ok(true) {
            runtime.backend.lid_added = true;
            runtime
                .backend
                .handle
                .insert_idle(|runtime| runtime.backend.lid_added = false);
        }
    }
    let touch = runtime.backend.touch_output();
    runtime
        .aurora
        .process_input(event, touch.as_ref().map(Positions::Panel));
    fulfil(runtime);
    runtime.redraw = true;
}

fn udev(
    runtime: &mut Runtime<Tty>,
    event: UdevEvent,
    signal: &smithay::reexports::calloop::LoopSignal,
) {
    let Runtime {
        backend: tty,
        aurora,
        redraw,
        error,
        ..
    } = runtime;
    match event {
        UdevEvent::Changed { device_id } if device_id == tty.node.dev_id() => {
            // Screens plugged in or out
            if !tty.paused {
                // By someone who is there
                aurora.idle_activity(Instant::now());
                tty.update_outputs(aurora);
                *redraw = true;
            }
        }
        UdevEvent::Removed { device_id } if device_id == tty.node.dev_id() => {
            *error = Some("the GPU was removed".into());
            signal.stop();
        }
        UdevEvent::Added { path, .. } => {
            println!("Leaving {} alone: Fluo drives one GPU", path.display());
        }
        _ => {}
    }
}

fn logind(runtime: &mut Runtime<Tty>, event: Logind) {
    let Runtime {
        backend: tty,
        aurora,
        redraw,
        ..
    } = runtime;
    match event {
        Logind::PauseDevice { major, minor, kind } => {
            if tty.is_gpu(major, minor) {
                tty.pause(aurora);
            }
            // logind waits for devices of this kind, or a timeout
            if kind == PauseKind::Pause
                && let Err(error) = tty.session.controller().pause_device_complete(major, minor)
            {
                eprintln!("Could not tell logind that {major}:{minor} is paused: {error}");
            }
        }
        Logind::ResumeDevice { major, minor } => {
            if tty.is_gpu(major, minor) {
                tty.resume(aurora);
                *redraw = true;
            }
        }
        Logind::Active(false) => {
            tty.libinput.suspend();
            tty.pause(aurora);
        }
        Logind::Active(true) => {
            if tty.libinput.resume().is_err() {
                eprintln!("libinput could not use the input devices again");
            }
            tty.resume(aurora);
            *redraw = true;
        }
        // The shell locks the screen before sleep, and holds it back meanwhile
        Logind::PrepareForSleep(true) => tty.backlight.restore(),
        Logind::PrepareForSleep(false) => {
            tty.woke_up(aurora);
            *redraw = true;
        }
    }
}
