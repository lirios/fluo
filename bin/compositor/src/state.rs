// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{HashMap, HashSet},
    error::Error,
};

use smithay::{
    backend::{allocator::dmabuf::Dmabuf, input::TouchSlot},
    desktop::{PopupManager, Space},
    input::{Seat, SeatState, keyboard::Keycode, pointer::CursorImageStatus},
    reexports::wayland_server::{DisplayHandle, protocol::wl_surface::WlSurface},
    utils::Serial,
    wayland::{
        compositor::CompositorState,
        cursor_shape::CursorShapeManagerState,
        dmabuf::{DmabufState, ImportNotifier},
        foreign_toplevel_list::ForeignToplevelListState,
        idle_inhibit::IdleInhibitManagerState,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState,
        output::OutputManagerState,
        selection::data_device::DataDeviceState,
        session_lock::SessionLockManagerState,
        shell::{
            wlr_layer::WlrLayerShellState,
            xdg::{PopupSurface, XdgShellState, decoration::XdgDecorationState},
        },
        shm::ShmState,
    },
};

use crate::{
    handlers::{
        OutputManagement, SessionLock, ShellLink, WlrForeignToplevelState, create_idle_notifier,
        lock_manager,
    },
    idle::Idle,
    input::{BackendRequest, PointerState, Switcher},
    keybindings::Bindings,
    outputs::Screens,
    peripherals::Keymap,
    setups::Setups,
    window::Window,
};

pub(crate) struct Aurora {
    pub(crate) display: DisplayHandle,
    pub(crate) compositor: CompositorState,
    pub(crate) xdg_shell: XdgShellState,
    pub(crate) layer_shell: WlrLayerShellState,
    pub(crate) foreign_toplevel_list: ForeignToplevelListState,
    pub(crate) wlr_foreign_toplevel: WlrForeignToplevelState,
    pub(crate) data_device: DataDeviceState,
    pub(crate) session_lock: SessionLockManagerState,
    /// Who gets the desktop's shortcuts instead of the compositor.
    pub(crate) shortcuts_inhibit: KeyboardShortcutsInhibitState,
    /// How long the user has been away, and what waits for that.
    pub(crate) idle: Idle,
    /// What the shell asks of the compositor, and the other way round.
    pub(crate) shell_link: ShellLink,
    pub(crate) shm: ShmState,
    /// Its global is created by the backend, which knows the renderer.
    pub(crate) dmabuf: DmabufState,
    /// Buffers waiting for the backend's renderer to import them.
    pub(crate) dmabuf_imports: Vec<(Dmabuf, ImportNotifier)>,
    pub(crate) seats: SeatState<Self>,
    pub(crate) seat: Seat<Self>,
    pub(crate) space: Space<Window>,
    /// What is plugged in, of which `space` has the outputs that are on.
    pub(crate) screens: Screens,
    /// How the screens were set up, to do it again when they are back.
    pub(crate) setups: Setups,
    /// The clients that set the screens up.
    pub(crate) output_management: OutputManagement,
    pub(crate) popups: PopupManager,
    /// A grab requested by a popup that does not have its parent yet.
    pub(crate) pending_popup_grab: Option<(PopupSurface, Seat<Self>, Serial)>,
    /// Every toplevel, from the least to the most recently used.
    pub(crate) windows: Vec<Window>,
    pub(crate) switcher: Option<Switcher>,
    pub(crate) pointer: PointerState,
    pub(crate) cursor_status: CursorImageStatus,
    pub(crate) dnd_icon: Option<WlSurface>,
    /// Keys taken by shortcuts, whose release is also kept from clients, with
    /// the name of the shortcut when the shell is to hear of the release.
    pub(crate) suppressed_keys: HashMap<Keycode, Option<&'static str>>,
    /// What the desktop's shortcuts do, from the settings.
    pub(crate) bindings: Bindings,
    /// The names the keymap of the keyboard was made from
    pub(crate) keymap: Keymap,
    /// A key asked to end the compositor.
    pub(crate) quit: bool,
    /// Fingers currently on the screen.
    pub(crate) touch_slots: HashSet<TouchSlot>,
    /// An exclusive layer surface holds the keyboard.
    pub(crate) layer_has_focus: bool,
    /// Set while the session is locked.
    pub(crate) lock: Option<SessionLock>,
    /// Asked for by keys, for the backend to do after the input event.
    pub(crate) backend_requests: Vec<BackendRequest>,
}

impl Aurora {
    pub(crate) fn new(display: &DisplayHandle) -> Result<Self, Box<dyn Error>> {
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(display, "fluo");
        seat.add_keyboard(Default::default(), 200, 25)?;
        seat.add_pointer();
        seat.add_touch();
        CursorShapeManagerState::new::<Self>(display);
        XdgDecorationState::new::<Self>(display);
        OutputManagerState::new_with_xdg_output::<Self>(display);
        IdleInhibitManagerState::new::<Self>(display);
        create_idle_notifier(display);

        Ok(Self {
            display: display.clone(),
            compositor: CompositorState::new_v6::<Self>(display),
            xdg_shell: XdgShellState::new::<Self>(display),
            layer_shell: WlrLayerShellState::new::<Self>(display),
            foreign_toplevel_list: ForeignToplevelListState::new::<Self>(display),
            wlr_foreign_toplevel: WlrForeignToplevelState::new(display),
            data_device: DataDeviceState::new::<Self>(display),
            session_lock: lock_manager(display),
            shell_link: ShellLink::new(display),
            shortcuts_inhibit: KeyboardShortcutsInhibitState::new::<Self>(display),
            idle: Idle::new(),
            shm: ShmState::new::<Self>(display, vec![]),
            dmabuf: DmabufState::new(),
            dmabuf_imports: Vec::new(),
            seats,
            seat,
            space: Space::default(),
            screens: Screens::default(),
            setups: Setups::default(),
            output_management: OutputManagement::new(display),
            popups: PopupManager::default(),
            pending_popup_grab: None,
            windows: Vec::new(),
            switcher: None,
            pointer: PointerState::default(),
            cursor_status: CursorImageStatus::default_named(),
            dnd_icon: None,
            suppressed_keys: HashMap::new(),
            bindings: Bindings::default(),
            keymap: Keymap::default(),
            quit: false,
            touch_slots: HashSet::new(),
            layer_has_focus: false,
            lock: None,
            backend_requests: Vec::new(),
        })
    }
}
