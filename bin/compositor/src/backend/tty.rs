// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The backend of a console: Fluo drives one screen with KMS, renders with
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
    desktop::layer_map_for_output,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode as PollMode, PostAction, RegistrationToken,
            channel::Event as Channel,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{self, connector, crtc},
        input::{Libinput, event::switch::Switch},
        wayland_server::{Display, DisplayHandle, backend::GlobalId},
    },
    utils::{DeviceFd, Transform},
};

use self::{
    outputs::{ConnectorInfo, choose_connector, choose_mode, docked, scan},
    pointers::Devices,
    session::LogindSession,
};
use crate::{
    backlight::{self, Backlight},
    cursor::Cursors,
    idle::{Stage, Watched},
    input::{BackendRequest, PowerKey},
    keybindings,
    logind::{self, Outcome, Request},
    peripherals::{self, PointerSettings},
    power::{self, Act, Policy, PowerPress, SUSPEND_RETRY, Settings},
    ready::Ready,
    render::OutputElement,
    runtime::{self, Runtime},
    shell::{self, Role},
    state::Aurora,
};

/// The formats of the buffers the screen shows, in order of preference.
const SCANOUT_FORMATS: [Fourcc; 2] = [Fourcc::Xrgb8888, Fourcc::Argb8888];

/// How long a screen that went away is still announced, so that clients
/// racing with it do not get a protocol error.
const GLOBAL_REMOVAL_DELAY: Duration = Duration::from_secs(10);

type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;
type Outputs = DrmOutputManager<Allocator, Exporter, (), DrmDeviceFd>;
type Scanout = DrmOutput<Allocator, Exporter, (), DrmDeviceFd>;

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

/// The screen Fluo drives.
struct Driven {
    connector: connector::Handle,
    crtc: crtc::Handle,
    mode: control::Mode,
    output: Output,
    global: GlobalId,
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
    driven: Option<Driven>,
    /// Set while another session has the GPU.
    paused: bool,
    cursors: Cursors,
    /// The backlight of the screen, which is restored when this goes
    backlight: Backlight,
    /// Asks logind for what it takes its hands for
    logind: Option<logind::Caller>,
    /// None when the settings cannot be read
    power: Option<Power>,
    role: Role,
    /// The screen is off, because the user is away
    blanked: bool,
    power_key: Option<HeldPowerKey>,
    /// Whether the lid is closed, as the last event told
    lid_closed: bool,
    /// Whether the lid is closed with another screen on
    docked: bool,
    /// Set while libinput adds a lid switch, which reports a closed lid
    /// without anyone closing it
    lid_added: bool,
    display: DisplayHandle,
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
        driven: None,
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
        display: display_handle.clone(),
        handle: handle.clone(),
        start: Instant::now(),
    };
    tty.update_outputs(&mut aurora);
    tty.apply_idle_stages(&mut aurora);
    // Start in the middle of the screen
    if let Some(geometry) = aurora.output_geometry() {
        aurora.move_pointer(
            (geometry.loc + geometry.size.downscale(2).to_point()).to_f64(),
            0,
        );
    }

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
}

impl Tty {
    /// Looks at the screens again, and drives another one if the one driven
    /// went away or a better one came.
    fn update_outputs(&mut self, aurora: &mut Aurora) {
        let connectors = match scan(self.outputs.device()) {
            Ok(connectors) => connectors,
            Err(error) => {
                eprintln!("Could not list the screens: {error}");
                return;
            }
        };
        let chosen = choose_connector(&connectors, self.lid_closed).map(|index| &connectors[index]);
        // Unplugging the other screen behind a closed lid leaves only the
        // panel, and nobody to look at it
        let undocked = std::mem::replace(&mut self.docked, docked(&connectors, self.lid_closed))
            && !self.docked;
        if undocked {
            self.lid_closed_request(false, false);
        }
        self.backlight
            .choose(chosen.map(|connector| connector.name.as_str()));
        let current = self.driven.as_ref().map(|driven| driven.connector);
        if current == chosen.map(|connector| connector.handle) {
            return;
        }
        if let Some(driven) = self.driven.take() {
            self.stop_driving(aurora, driven);
        }
        match chosen {
            Some(connector) => match self.drive(aurora, connector) {
                Ok(driven) => self.driven = Some(driven),
                Err(error) => eprintln!("Could not drive {}: {error}", connector.name),
            },
            None => println!("No screen is plugged in"),
        }
        if let Some(driven) = &self.driven {
            layer_map_for_output(&driven.output).arrange();
            aurora.rearrange_windows();
            aurora.configure_lock_surface();
        }
    }

    fn drive(
        &mut self,
        aurora: &mut Aurora,
        connector: &ConnectorInfo,
    ) -> Result<Driven, Box<dyn Error>> {
        let mode = choose_mode(&connector.modes).ok_or("it has no modes")?;
        let crtc = *connector.crtcs.first().ok_or("no CRTC can drive it")?;
        let (width, height) = connector.size_mm;
        let output = Output::new(
            connector.name.clone(),
            PhysicalProperties {
                size: (width as i32, height as i32).into(),
                subpixel: Subpixel::Unknown,
                make: "Unknown".into(),
                model: "Unknown".into(),
            },
        );
        let shown = Mode::from(mode);
        output.change_current_state(
            Some(shown),
            Some(Transform::Normal),
            None,
            Some((0, 0).into()),
        );
        output.set_preferred(shown);
        let scanout = self.outputs.initialize_output::<_, OutputElement>(
            crtc,
            mode,
            &[connector.handle],
            &output,
            None,
            &mut self.renderer,
            &DrmOutputRenderElements::default(),
        )?;
        let global = output.create_global::<Aurora>(&self.display);
        aurora.space.map_output(&output, (0, 0));
        println!(
            "Driving {} at {}x{}@{}",
            connector.name,
            shown.size.w,
            shown.size.h,
            mode.vrefresh()
        );
        Ok(Driven {
            connector: connector.handle,
            crtc,
            mode,
            output,
            global,
            scanout,
            frame: Frame::Idle,
            frame_callbacks: None,
        })
    }

    fn stop_driving(&mut self, aurora: &mut Aurora, driven: Driven) {
        println!("Not driving {} anymore", driven.output.name());
        aurora.space.unmap_output(&driven.output);
        if let Some(token) = driven.frame_callbacks {
            self.handle.remove(token);
        }
        let display = self.display.clone();
        display.disable_global::<Aurora>(driven.global.clone());
        let global = driven.global;
        let removal = Timer::from_duration(GLOBAL_REMOVAL_DELAY);
        let result = self.handle.insert_source(removal, move |_, _, _| {
            display.remove_global::<Aurora>(global.clone());
            TimeoutAction::Drop
        });
        if let Err(error) = result {
            eprintln!("Could not remove the screen's global later: {error}");
        }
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

    /// Turns the screen off, or on again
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
        if let Some(driven) = &mut self.driven {
            if let Err(error) = driven
                .scanout
                .with_compositor(|compositor| compositor.clear())
            {
                eprintln!("Could not blank the screen: {error}");
                // It still shows the session, so a lock has to draw over it
                self.blanked = false;
                return;
            }
            driven.frame = Frame::Idle;
            if let Some(token) = driven.frame_callbacks.take() {
                self.handle.remove(token);
            }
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
        if let Some(driven) = &mut self.driven {
            driven.frame = Frame::Idle;
            if let Some(token) = driven.frame_callbacks.take() {
                self.handle.remove(token);
            }
        }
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

    /// After sleep, the screen may have lost what was set on it.
    fn woke_up(&mut self, aurora: &mut Aurora) {
        if self.paused {
            // Resuming does this already
            return;
        }
        if let Some(driven) = &self.driven {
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

    /// Forget the frame in flight, which no vblank will end.
    fn restart_frames(&mut self) {
        if let Some(driven) = &mut self.driven {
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
        let Some(driven) = self.driven.as_mut() else {
            // Nothing of the session can be seen
            aurora.confirm_lock();
            return Ok(());
        };
        if driven.frame != Frame::Idle {
            driven.frame = Frame::QueuedAndDirty;
            return Ok(());
        }

        let time = self.start.elapsed();
        aurora.space.refresh();
        aurora.popups.cleanup();
        aurora.refresh_pointer_focus(time.as_millis() as u32);
        let mut elements =
            aurora.cursor_elements(&mut self.renderer, &driven.output, &mut self.cursors);
        elements.extend(aurora.output_elements(&mut self.renderer, &driven.output));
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
                driven.frame_callbacks = self
                    .handle
                    .insert_source(Timer::from_duration(refresh), |_, _, runtime| {
                        let Runtime {
                            backend: tty,
                            aurora,
                            ..
                        } = runtime;
                        if let Some(driven) = tty.driven.as_mut() {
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
        aurora.confirm_lock();
        Ok(())
    }
}

/// Draws a new frame, or asks the one in flight to be followed by another.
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
    let again = {
        let Runtime {
            backend: tty,
            aurora,
            ..
        } = runtime;
        let Some(driven) = tty.driven.as_mut().filter(|driven| driven.crtc == crtc) else {
            return;
        };
        if let Err(error) = driven.scanout.frame_submitted() {
            eprintln!("Could not finish the frame: {error}");
        }
        let dirty = driven.frame == Frame::QueuedAndDirty;
        driven.frame = Frame::Idle;
        dirty || aurora.is_animating()
    };
    if again {
        render(runtime);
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
    runtime.aurora.process_input(event);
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
