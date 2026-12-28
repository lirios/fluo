// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A toplevel window and its decorations.
//!
//! [`Window`] hides the difference between client-side decorations (CSD), where the
//! client draws its own frame, and server-side decorations (SSD), where Fluo draws a
//! titlebar and borders around the client. Its [`SpaceElement`] geometry is always the
//! outer rectangle of what the user sees as the window, so placement, maximizing and
//! hit testing work the same in both modes.

pub(crate) mod animation;
mod decoration;
pub(crate) mod frame;
mod management;
mod surface;

use std::{
    cell::{Ref, RefCell},
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

use smithay::{
    backend::renderer::{
        element::{
            AsRenderElements, Kind, memory::MemoryRenderBufferRenderElement,
            solid::SolidColorRenderElement, surface::WaylandSurfaceRenderElement,
        },
        gles::GlesRenderer,
    },
    desktop::{WindowSurfaceType, space::SpaceElement},
    output::{Output, WeakOutput},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Point, Rectangle, Scale, Size},
    wayland::{
        compositor::SurfaceData, foreign_toplevel_list::ForeignToplevelHandle,
        shell::xdg::ToplevelSurface,
    },
};

use animation::Animation;
use decoration::{Appearance, Decoration};
use frame::{BORDER, Button, Edges, Insets, Part, RESIZE_MARGIN, TITLEBAR_HEIGHT};

use crate::render::WindowElement;

/// Identifies a window independently of the protocol behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowId(u64);

/// How a window is arranged while it is not fullscreen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    #[default]
    Floating,
    Maximized,
    TiledLeft,
    TiledRight,
}

/// Position and size to go back to when a window floats again.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Restore {
    pub(crate) location: Point<i32, Logical>,
    pub(crate) size: Size<i32, Logical>,
}

/// Keeps the opposite edge still while a window is resized from the top or left.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ResizeAnchor {
    pub(crate) edges: Edges,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
    /// The grab ended and the anchor goes away with the client's final commit.
    pub(crate) finished: bool,
}

/// A task bar's icon for a window, relative to the task bar's surface.
#[derive(Clone, Debug)]
pub(crate) struct Icon {
    pub(crate) surface: WlSurface,
    pub(crate) rect: Rectangle<i32, Logical>,
}

#[derive(Default)]
pub(crate) struct WindowState {
    pub(crate) mapped: bool,
    pub(crate) minimized: bool,
    pub(crate) layout: Layout,
    pub(crate) restore: Option<Restore>,
    pub(crate) resize: Option<ResizeAnchor>,
    /// Where a minimized window was.
    pub(crate) hidden_at: Point<i32, Logical>,
    /// The output to open on, for a window that is not mapped yet.
    pub(crate) wanted_output: Option<WeakOutput>,
    /// Where task bars show it, one for each of their surfaces: there may be a
    /// task bar on every output.
    pub(crate) icons: Vec<Icon>,
    pub(crate) animation: Option<Animation>,
    pub(crate) hovered: Option<Button>,
    pub(crate) pressed: Option<Button>,
    /// Its `ext-foreign-toplevel-list` entry.
    pub(crate) listing: Option<ForeignToplevelHandle>,
    decoration: Option<Decoration>,
}

struct Inner {
    id: WindowId,
    window: smithay::desktop::Window,
    state: RefCell<WindowState>,
}

#[derive(Clone)]
pub(crate) struct Window(Rc<Inner>);

impl PartialEq for Window {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What is under a point of a window.
pub(crate) enum Hit {
    /// A client surface and its location relative to the window's buffer origin.
    Surface(WlSurface, Point<i32, Logical>),
    /// A part of the server-side decorations.
    Decoration(Part),
}

impl Window {
    pub(crate) fn new(toplevel: ToplevelSurface) -> Self {
        Self::from_desktop(smithay::desktop::Window::new_wayland_window(toplevel))
    }

    fn from_desktop(window: smithay::desktop::Window) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Self(Rc::new(Inner {
            id: WindowId(NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            window,
            state: RefCell::default(),
        }))
    }

    pub(crate) fn id(&self) -> WindowId {
        self.0.id
    }

    pub(crate) fn state(&self) -> Ref<'_, WindowState> {
        self.0.state.borrow()
    }

    pub(crate) fn update_state<T>(&self, f: impl FnOnce(&mut WindowState) -> T) -> T {
        f(&mut self.0.state.borrow_mut())
    }

    pub(crate) fn on_commit(&self) {
        self.0.window.on_commit();
    }

    /// Decoration sizes of the configuration being sent to the client, to size it with.
    pub(crate) fn pending_insets(&self) -> Insets {
        Insets::new(self.will_be_decorated())
    }

    pub(crate) fn insets(&self) -> Insets {
        Insets::new(self.is_decorated())
    }

    /// The client's window geometry, relative to its buffer origin.
    pub(crate) fn content(&self) -> Rectangle<i32, Logical> {
        SpaceElement::geometry(&self.0.window)
    }

    pub(crate) fn is_resizable(&self) -> bool {
        let (min, max) = self.size_limits();
        let fixed = min.w > 0 && min == max;
        !fixed && self.state().layout != Layout::Maximized
    }

    /// Find what is at `point`, relative to the window's buffer origin.
    pub(crate) fn hit(&self, point: Point<f64, Logical>) -> Option<Hit> {
        let window = &self.0.window;
        let surface = |kind| {
            window
                .surface_under(point, kind)
                .map(|(surface, offset)| Hit::Surface(surface, offset))
        };
        if !self.is_decorated() {
            return surface(WindowSurfaceType::ALL);
        }
        // Popups may overlap the decorations, which in turn cover the toplevel
        surface(WindowSurfaceType::POPUP)
            .or_else(|| {
                let frame = self.insets().outer(self.content());
                frame::part_at(frame.size, point - frame.loc.to_f64(), self.is_resizable())
                    .map(Hit::Decoration)
            })
            .or_else(|| surface(WindowSurfaceType::ALL))
    }

    /// Bring the cached decoration buffers up to date before rendering.
    pub(crate) fn update_decoration(&self, scale: i32) {
        if !self.is_decorated() {
            self.update_state(|state| state.decoration = None);
            return;
        }
        let frame = self.insets().outer(self.content());
        let title = self.title();
        let active = self.is_activated();
        let fullscreen = self.is_fullscreen();
        self.update_state(|state| {
            let appearance = Appearance {
                width: frame.size.w,
                scale,
                title,
                active,
                rounded: !fullscreen && state.layout == Layout::Floating,
                maximized: state.layout == Layout::Maximized,
                hovered: state.hovered,
                pressed: state.pressed,
            };
            Decoration::update(&mut state.decoration, appearance, frame.size.h);
        });
    }

    /// Render elements of the window, front to back. `origin` is where the client's
    /// buffer is drawn.
    pub(crate) fn render_elements(
        &self,
        renderer: &mut GlesRenderer,
        origin: Point<i32, Logical>,
        scale: Scale<f64>,
        alpha: f32,
    ) -> Vec<WindowElement> {
        let physical = origin.to_f64().to_physical(scale).to_i32_round();
        let mut elements: Vec<WindowElement> =
            AsRenderElements::<GlesRenderer>::render_elements::<
                WaylandSurfaceRenderElement<GlesRenderer>,
            >(&self.0.window, renderer, physical, scale, alpha)
            .into_iter()
            .map(WindowElement::from)
            .collect();

        // Decorations go below the client so its popups can cover them
        let state = self.state();
        let Some(decoration) = state.decoration.as_ref().filter(|_| self.is_decorated()) else {
            return elements;
        };
        let frame = self.insets().outer(self.content());
        let top_left = origin + frame.loc;
        let at = |x: i32, y: i32| (top_left + Point::from((x, y))).to_f64().to_physical(scale);

        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at(0, 0),
            &decoration.titlebar,
            Some(alpha),
            None,
            None,
            Kind::Unspecified,
        ) {
            Ok(titlebar) => elements.push(titlebar.into()),
            Err(error) => eprintln!("Could not upload titlebar: {error}"),
        }
        let below_titlebar = BORDER + TITLEBAR_HEIGHT;
        let positions = [
            (0, below_titlebar),
            (frame.size.w - BORDER, below_titlebar),
            (0, frame.size.h - BORDER),
        ];
        for (border, (x, y)) in decoration.borders.iter().zip(positions) {
            elements.push(
                SolidColorRenderElement::from_buffer(
                    border,
                    at(x, y).to_i32_round(),
                    scale,
                    alpha,
                    Kind::Unspecified,
                )
                .into(),
            );
        }
        elements
    }

    /// Goes over the client's surfaces, with its popups.
    pub(crate) fn with_surfaces(&self, processor: impl FnMut(&WlSurface, &SurfaceData)) {
        self.0.window.with_surfaces(processor);
    }

    pub(crate) fn send_frame(&self, output: &Output, time: std::time::Duration) {
        self.0
            .window
            .send_frame(output, time, None, |_, _| Some(output.clone()));
    }
}

impl IsAlive for Window {
    fn alive(&self) -> bool {
        self.0.window.alive()
    }
}

impl SpaceElement for Window {
    fn geometry(&self) -> Rectangle<i32, Logical> {
        self.insets().outer(self.content())
    }

    fn bbox(&self) -> Rectangle<i32, Logical> {
        let client = SpaceElement::bbox(&self.0.window);
        if !self.is_decorated() {
            return client;
        }
        let margin = Point::from((RESIZE_MARGIN, RESIZE_MARGIN));
        let mut frame = SpaceElement::geometry(self);
        frame.loc -= margin;
        frame.size.w += 2 * RESIZE_MARGIN;
        frame.size.h = (frame.size.h + 2 * RESIZE_MARGIN).max(TITLEBAR_HEIGHT);
        client.merge(frame)
    }

    fn is_in_input_region(&self, point: &Point<f64, Logical>) -> bool {
        self.hit(*point).is_some()
    }

    fn set_activate(&self, activated: bool) {
        SpaceElement::set_activate(&self.0.window, activated);
    }

    fn output_enter(&self, output: &Output, overlap: Rectangle<i32, Logical>) {
        SpaceElement::output_enter(&self.0.window, output, overlap);
    }

    fn output_leave(&self, output: &Output) {
        SpaceElement::output_leave(&self.0.window, output);
    }

    fn refresh(&self) {
        SpaceElement::refresh(&self.0.window);
    }
}
