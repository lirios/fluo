// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A minimal Wayland client that records what the compositor tells it.

use std::{
    fs::File,
    os::unix::fs::FileExt,
    os::{fd::AsFd, unix::net::UnixStream},
};

use fluo_shell_protocol::client::fluo_shell_v1::{self, FluoShellV1};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::WlBuffer, wl_callback, wl_compositor::WlCompositor, wl_keyboard, wl_output,
        wl_pointer, wl_registry::WlRegistry, wl_seat::WlSeat, wl_shm, wl_shm_pool::WlShmPool,
        wl_surface::WlSurface, wl_touch,
    },
};
use wayland_protocols::ext::idle_notify::v1::client::{
    ext_idle_notification_v1::{self, ExtIdleNotificationV1},
    ext_idle_notifier_v1::ExtIdleNotifierV1,
};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_surface_v1::{self, ExtSessionLockSurfaceV1},
    ext_session_lock_v1::{self, ExtSessionLockV1},
};
use wayland_protocols::wp::{
    idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
        zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
    },
    keyboard_shortcuts_inhibit::zv1::client::{
        zwp_keyboard_shortcuts_inhibit_manager_v1::ZwpKeyboardShortcutsInhibitManagerV1,
        zwp_keyboard_shortcuts_inhibitor_v1::{self, ZwpKeyboardShortcutsInhibitorV1},
    },
};
use wayland_protocols::xdg::{
    decoration::zv1::client::{
        zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
        zxdg_toplevel_decoration_v1::{self, ZxdgToplevelDecorationV1},
    },
    shell::client::{
        xdg_popup::{self, XdgPopup},
        xdg_positioner::XdgPositioner,
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::XdgWmBase,
    },
};
use wayland_protocols_wlr::{
    foreign_toplevel::v1::client::{
        zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1,
        zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
    },
    layer_shell::v1::client::{
        zwlr_layer_shell_v1::{self, ZwlrLayerShellV1},
        zwlr_layer_surface_v1::{self, ZwlrLayerSurfaceV1},
    },
};

/// The latest configuration of one toplevel.
#[derive(Default)]
pub(super) struct Toplevel {
    pub(super) size: (i32, i32),
    pub(super) states: Vec<xdg_toplevel::State>,
    pub(super) mode: Option<zxdg_toplevel_decoration_v1::Mode>,
    pub(super) serial: Option<u32>,
    pub(super) closed: bool,
}

#[derive(Default)]
pub(super) struct Recorded {
    pub(super) toplevels: Vec<Toplevel>,
    pub(super) keys: Vec<u32>,
    /// Every keymap received, the latest last
    pub(super) keymaps: Vec<String>,
    /// The latest rate and delay of key repeats
    pub(super) repeat_info: Option<(i32, i32)>,
    /// Which way each scroll was, compared with the fingers or the wheel
    pub(super) scroll_directions: Vec<wl_pointer::AxisRelativeDirection>,
    /// Every input event with the id of the surface it was sent to.
    pub(super) input: Vec<(u32, &'static str)>,
    keyboard_focus: u32,
    pointer_focus: u32,
    touches: Vec<(i32, u32)>,
    /// Task bar handles, in the order the windows were created.
    pub(super) handles: Vec<ZwlrForeignToplevelHandleV1>,
    pub(super) button_serial: Option<u32>,
    /// Size of the latest layer surface configure.
    pub(super) layer_size: (u32, u32),
    /// How many popups the compositor dismissed.
    pub(super) dismissed_popups: usize,
    /// How many locks were confirmed, and how many refused.
    pub(super) locked: usize,
    pub(super) refused_locks: usize,
    /// Size of the latest lock surface configure.
    pub(super) lock_size: (u32, u32),
    pub(super) synced: bool,
    /// The serials of the power menus the compositor asked for.
    pub(super) power_menus: Vec<u32>,
    /// The shortcuts the shell was told about, and whether each was pressed
    pub(super) shortcuts: Vec<(String, bool)>,
    /// The brightness the shell was told about, in percent
    pub(super) brightness: Vec<u32>,
    /// What the idle notifications told, by the number given to each
    pub(super) idle: Vec<(usize, bool)>,
    /// Whether the shortcuts inhibitor was told to be active, each time
    pub(super) inhibiting: Vec<bool>,
}

pub(super) struct Surface {
    pub(super) surface: WlSurface,
    pub(super) xdg: XdgSurface,
    pub(super) toplevel: XdgToplevel,
    pub(super) decoration: Option<ZxdgToplevelDecorationV1>,
}

pub(super) struct Popup {
    surface: WlSurface,
    pub(super) xdg: XdgSurface,
    popup: XdgPopup,
}

impl Popup {
    /// Object id of the surface, which the compositor uses too.
    pub(super) fn surface_id(&self) -> u32 {
        self.surface.id().protocol_id()
    }

    pub(super) fn destroy(self) {
        self.popup.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

pub(super) struct Client {
    pub(super) connection: Connection,
    pub(super) queue: Option<EventQueue<Recorded>>,
    pub(super) recorded: Recorded,
    pub(super) seat: Option<WlSeat>,
    globals: Option<Globals>,
    list: Option<GlobalList>,
}

struct Globals {
    compositor: WlCompositor,
    shm: wl_shm::WlShm,
    wm_base: XdgWmBase,
    decorations: ZxdgDecorationManagerV1,
    layer_shell: ZwlrLayerShellV1,
    output: wl_output::WlOutput,
    /// Only offered to the shell.
    lock_manager: Option<ExtSessionLockManagerV1>,
    /// Only offered to the shell.
    shell_link: Option<FluoShellV1>,
}

impl Client {
    pub(super) fn new(socket: UnixStream) -> Self {
        Self {
            connection: Connection::from_socket(socket).unwrap(),
            queue: None,
            recorded: Recorded::default(),
            seat: None,
            globals: None,
            list: None,
        }
    }

    /// Bind the globals. The server must be dispatched while this runs.
    pub(super) fn bind(&mut self) {
        let (list, queue) = registry_queue_init::<Recorded>(&self.connection).unwrap();
        let qh = queue.handle();
        let seat: WlSeat = list.bind(&qh, 1..=9, ()).unwrap();
        seat.get_keyboard(&qh, ());
        seat.get_pointer(&qh, ());
        seat.get_touch(&qh, ());
        self.seat = Some(seat);
        self.globals = Some(Globals {
            compositor: list.bind(&qh, 1..=5, ()).unwrap(),
            shm: list.bind(&qh, 1..=1, ()).unwrap(),
            wm_base: list.bind(&qh, 1..=5, ()).unwrap(),
            decorations: list.bind(&qh, 1..=1, ()).unwrap(),
            layer_shell: list.bind(&qh, 1..=4, ()).unwrap(),
            output: list.bind(&qh, 1..=4, ()).unwrap(),
            lock_manager: list.bind(&qh, 1..=1, ()).ok(),
            shell_link: list.bind(&qh, 1..=1, ()).ok(),
        });
        self.queue = Some(queue);
        self.list = Some(list);
    }

    fn globals(&self) -> &Globals {
        self.globals.as_ref().unwrap()
    }

    fn qh(&self) -> QueueHandle<Recorded> {
        self.queue.as_ref().unwrap().handle()
    }

    pub(super) fn buffer(&self, width: i32, height: i32) -> WlBuffer {
        let path = std::env::temp_dir().join(format!(
            "fluo-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(&path).unwrap();
        let bytes = width * height * 4;
        file.set_len(bytes as u64).unwrap();
        let pool = self
            .globals()
            .shm
            .create_pool(file.as_fd(), bytes, &self.qh(), ());
        let buffer = pool.create_buffer(
            0,
            width,
            height,
            width * 4,
            wl_shm::Format::Argb8888,
            &self.qh(),
            (),
        );
        pool.destroy();
        buffer
    }

    pub(super) fn has_shell_link(&self) -> bool {
        self.globals().shell_link.is_some()
    }

    /// Tell the compositor that the power menu of `serial` is shown.
    pub(super) fn power_menu_shown(&self, serial: u32) {
        self.globals()
            .shell_link
            .as_ref()
            .unwrap()
            .power_menu_shown(serial);
        self.connection.flush().unwrap();
    }

    pub(super) fn can_lock(&self) -> bool {
        self.globals().lock_manager.is_some()
    }

    pub(super) fn lock(&self) -> ExtSessionLockV1 {
        let manager = self.globals().lock_manager.as_ref().unwrap();
        manager.lock(&self.qh(), ())
    }

    pub(super) fn lock_surface(
        &self,
        lock: &ExtSessionLockV1,
    ) -> (WlSurface, ExtSessionLockSurfaceV1) {
        let qh = self.qh();
        let globals = self.globals();
        let surface = globals.compositor.create_surface(&qh, ());
        let role = lock.get_lock_surface(&surface, &globals.output, &qh, ());
        (surface, role)
    }

    /// Create a toplevel and do its initial commit.
    pub(super) fn toplevel(&mut self, server_decorations: bool) -> Surface {
        let index = self.recorded.toplevels.len();
        self.recorded.toplevels.push(Toplevel::default());
        let qh = self.qh();
        let globals = self.globals();
        let surface = globals.compositor.create_surface(&qh, ());
        let xdg = globals.wm_base.get_xdg_surface(&surface, &qh, index);
        let toplevel = xdg.get_toplevel(&qh, index);
        let decoration = server_decorations.then(|| {
            globals
                .decorations
                .get_toplevel_decoration(&toplevel, &qh, index)
        });
        toplevel.set_title(format!("Window {index}"));
        surface.commit();
        Surface {
            surface,
            xdg,
            toplevel,
            decoration,
        }
    }

    /// An idle notification, of input alone if `input_only`.
    pub(super) fn idle_notification(
        &self,
        number: usize,
        timeout_ms: u32,
        input_only: bool,
    ) -> ExtIdleNotificationV1 {
        let qh = self.qh();
        let list = self.list.as_ref().unwrap();
        let notifier: ExtIdleNotifierV1 = list.bind(&qh, 2..=2, ()).unwrap();
        let seat = self.seat.as_ref().unwrap();
        if input_only {
            notifier.get_input_idle_notification(timeout_ms, seat, &qh, number)
        } else {
            notifier.get_idle_notification(timeout_ms, seat, &qh, number)
        }
    }

    pub(super) fn inhibit_idle(&self, surface: &WlSurface) -> ZwpIdleInhibitorV1 {
        let qh = self.qh();
        let list = self.list.as_ref().unwrap();
        let manager: ZwpIdleInhibitManagerV1 = list.bind(&qh, 1..=1, ()).unwrap();
        manager.create_inhibitor(surface, &qh, ())
    }

    pub(super) fn inhibit_shortcuts(&self, surface: &WlSurface) -> ZwpKeyboardShortcutsInhibitorV1 {
        let qh = self.qh();
        let list = self.list.as_ref().unwrap();
        let manager: ZwpKeyboardShortcutsInhibitManagerV1 = list.bind(&qh, 1..=1, ()).unwrap();
        manager.inhibit_shortcuts(surface, self.seat.as_ref().unwrap(), &qh, ())
    }

    /// Start listing windows, like a task bar does.
    pub(super) fn watch_toplevels(&self) {
        let list = self.list.as_ref().unwrap();
        let _: ZwlrForeignToplevelManagerV1 = list.bind(&self.qh(), 1..=3, ()).unwrap();
    }

    /// A panel reserving `height` pixels at the bottom of the output.
    pub(super) fn panel(&self, height: i32) -> (WlSurface, ZwlrLayerSurfaceV1) {
        let qh = self.qh();
        let globals = self.globals();
        let surface = globals.compositor.create_surface(&qh, ());
        let layer = globals.layer_shell.get_layer_surface(
            &surface,
            None,
            zwlr_layer_shell_v1::Layer::Top,
            "panel".into(),
            &qh,
            (),
        );
        use zwlr_layer_surface_v1::Anchor;
        layer.set_anchor(Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer.set_size(0, height as u32);
        layer.set_exclusive_zone(height);
        surface.commit();
        (surface, layer)
    }

    /// A popup of a panel that grabs the input, with the requests in the order
    /// Qt sends them: the grab comes before the popup gets its parent.
    pub(super) fn panel_popup(&self, panel: &ZwlrLayerSurfaceV1, serial: u32) -> Popup {
        let qh = self.qh();
        let globals = self.globals();
        let surface = globals.compositor.create_surface(&qh, ());
        let xdg = globals.wm_base.get_xdg_surface(&surface, &qh, ());
        let positioner = globals.wm_base.create_positioner(&qh, ());
        positioner.set_size(200, 200);
        positioner.set_anchor_rect(0, 0, 10, 10);
        let popup = xdg.get_popup(None, &positioner, &qh, ());
        popup.grab(self.seat.as_ref().unwrap(), serial);
        panel.get_popup(&popup);
        positioner.destroy();
        surface.commit();
        Popup {
            surface,
            xdg,
            popup,
        }
    }

    /// A menu that grabs the input, opened from a window or from another menu.
    pub(super) fn menu(&self, parent: &XdgSurface, serial: u32) -> Popup {
        let qh = self.qh();
        let globals = self.globals();
        let surface = globals.compositor.create_surface(&qh, ());
        let xdg = globals.wm_base.get_xdg_surface(&surface, &qh, ());
        let positioner = globals.wm_base.create_positioner(&qh, ());
        positioner.set_size(100, 100);
        positioner.set_anchor_rect(0, 0, 10, 10);
        let popup = xdg.get_popup(Some(parent), &positioner, &qh, ());
        popup.grab(self.seat.as_ref().unwrap(), serial);
        positioner.destroy();
        surface.commit();
        Popup {
            surface,
            xdg,
            popup,
        }
    }

    /// Give `surface` a layer role that covers the output, leaving the size unset.
    pub(super) fn overlay(&self, surface: &WlSurface) -> ZwlrLayerSurfaceV1 {
        let layer = self.globals().layer_shell.get_layer_surface(
            surface,
            None,
            zwlr_layer_shell_v1::Layer::Overlay,
            "overlay".into(),
            &self.qh(),
            (),
        );
        layer.set_anchor(zwlr_layer_surface_v1::Anchor::all());
        surface.commit();
        layer
    }
}

impl Dispatch<FluoShellV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &FluoShellV1,
        event: fluo_shell_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            fluo_shell_v1::Event::PowerMenu { serial } => state.power_menus.push(serial),
            fluo_shell_v1::Event::Brightness { percent } => state.brightness.push(percent),
            fluo_shell_v1::Event::Shortcut {
                name,
                state: key_state,
                ..
            } => state.shortcuts.push((
                name,
                key_state == WEnum::Value(fluo_shell_v1::KeyState::Pressed),
            )),
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => state.locked += 1,
            ext_session_lock_v1::Event::Finished => state.refused_locks += 1,
            _ => {}
        }
    }
}

impl Dispatch<ExtSessionLockSurfaceV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        proxy: &ExtSessionLockSurfaceV1,
        event: ext_session_lock_surface_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let ext_session_lock_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            state.lock_size = (width, height);
            proxy.ack_configure(serial);
        }
    }
}

impl Dispatch<XdgPopup, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &XdgPopup,
        event: xdg_popup::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let xdg_popup::Event::PopupDone = event {
            state.dismissed_popups += 1;
        }
    }
}

impl Dispatch<XdgSurface, usize> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &XdgSurface,
        event: xdg_surface::Event,
        index: &usize,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            state.toplevels[*index].serial = Some(serial);
        }
    }
}

impl Dispatch<XdgToplevel, usize> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &XdgToplevel,
        event: xdg_toplevel::Event,
        index: &usize,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let toplevel = &mut state.toplevels[*index];
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                toplevel.size = (width, height);
                toplevel.states = states
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter_map(|bytes| {
                        xdg_toplevel::State::try_from(u32::from_ne_bytes(*bytes)).ok()
                    })
                    .collect();
            }
            xdg_toplevel::Event::Close => toplevel.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<ZxdgToplevelDecorationV1, usize> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        index: &usize,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
            state.toplevels[*index].mode = mode.into_result().ok();
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } => {
                state.keyboard_focus = surface.id().protocol_id();
            }
            wl_keyboard::Event::Leave { .. } => state.keyboard_focus = 0,
            wl_keyboard::Event::Keymap { fd, size, .. } => {
                // Shared, so read from the start whatever the offset is
                let mut bytes = vec![0; size as usize];
                File::from(fd).read_exact_at(&mut bytes, 0).unwrap();
                state
                    .keymaps
                    .push(String::from_utf8_lossy(&bytes).into_owned());
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                state.repeat_info = Some((rate, delay));
            }
            wl_keyboard::Event::Key { key, .. } => {
                state.keys.push(key);
                state.input.push((state.keyboard_focus, "key"));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let name = match event {
            wl_pointer::Event::Enter { surface, .. } => {
                state.pointer_focus = surface.id().protocol_id();
                "enter"
            }
            wl_pointer::Event::Motion { .. } => "motion",
            wl_pointer::Event::Button { serial, .. } => {
                state.button_serial = Some(serial);
                "button"
            }
            wl_pointer::Event::Axis { .. } => "axis",
            wl_pointer::Event::AxisRelativeDirection { direction, .. } => {
                state.scroll_directions.extend(direction.into_result().ok());
                return;
            }
            wl_pointer::Event::Leave { .. } => {
                state.pointer_focus = 0;
                return;
            }
            _ => return,
        };
        state.input.push((state.pointer_focus, name));
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        let of = |touches: &[(i32, u32)], id| {
            let found = touches.iter().find(|(slot, _)| *slot == id);
            found.map_or(0, |(_, surface)| *surface)
        };
        match event {
            wl_touch::Event::Down { surface, id, .. } => {
                let surface = surface.id().protocol_id();
                state.touches.push((id, surface));
                state.input.push((surface, "down"));
            }
            wl_touch::Event::Motion { id, .. } => {
                state.input.push((of(&state.touches, id), "touch motion"));
            }
            wl_touch::Event::Up { id, .. } => {
                state.input.push((of(&state.touches, id), "up"));
                state.touches.retain(|(slot, _)| *slot != id);
            }
            wl_touch::Event::Cancel => state.touches.clear(),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        proxy: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwlr_layer_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            state.layer_size = (width, height);
            proxy.ack_configure(serial);
        }
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        if let zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } = event {
            state.handles.push(toplevel);
        }
    }

    wayland_client::event_created_child!(Recorded, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ExtIdleNotificationV1, usize> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        number: &usize,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            ext_idle_notification_v1::Event::Idled => state.idle.push((*number, true)),
            ext_idle_notification_v1::Event::Resumed => state.idle.push((*number, false)),
            _ => {}
        }
    }
}

impl Dispatch<ZwpKeyboardShortcutsInhibitorV1, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &ZwpKeyboardShortcutsInhibitorV1,
        event: zwp_keyboard_shortcuts_inhibitor_v1::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        match event {
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Active => state.inhibiting.push(true),
            zwp_keyboard_shortcuts_inhibitor_v1::Event::Inactive => state.inhibiting.push(false),
            _ => {}
        }
    }
}

delegate_noop!(Recorded: ignore ExtIdleNotifierV1);
delegate_noop!(Recorded: ignore ZwpIdleInhibitManagerV1);
delegate_noop!(Recorded: ignore ZwpIdleInhibitorV1);
delegate_noop!(Recorded: ignore ZwpKeyboardShortcutsInhibitManagerV1);

impl Dispatch<wl_callback::WlCallback, ()> for Recorded {
    fn event(
        state: &mut Self,
        _proxy: &wl_callback::WlCallback,
        _event: wl_callback::Event,
        _data: &(),
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        state.synced = true;
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Recorded {
    fn event(
        _state: &mut Self,
        _proxy: &WlRegistry,
        _event: <WlRegistry as wayland_client::Proxy>::Event,
        _data: &GlobalListContents,
        _connection: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Recorded: ignore WlCompositor);
delegate_noop!(Recorded: ignore wl_output::WlOutput);
delegate_noop!(Recorded: ignore ExtSessionLockManagerV1);
delegate_noop!(Recorded: ignore WlSurface);
delegate_noop!(Recorded: ignore WlSeat);
delegate_noop!(Recorded: ignore wl_shm::WlShm);
delegate_noop!(Recorded: ignore WlShmPool);
delegate_noop!(Recorded: ignore WlBuffer);
delegate_noop!(Recorded: ignore XdgWmBase);
delegate_noop!(Recorded: ignore XdgPositioner);
delegate_noop!(Recorded: ignore XdgSurface);
delegate_noop!(Recorded: ignore ZxdgDecorationManagerV1);
delegate_noop!(Recorded: ignore ZwlrLayerShellV1);
delegate_noop!(Recorded: ignore ZwlrForeignToplevelHandleV1);
