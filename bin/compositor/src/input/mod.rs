// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Routing of keyboard, pointer and touch input.

pub(crate) mod grabs;
mod keyboard;
mod pointer;
mod touch;

use std::time::Instant;

use smithay::{
    backend::input::{
        AbsolutePositionEvent, InputBackend, InputEvent, Switch, SwitchState, SwitchToggleEvent,
    },
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
    wayland::shell::wlr_layer::Layer,
};

pub(crate) use keyboard::Switcher;
pub(crate) use pointer::PointerState;

use crate::{
    idle::Stage,
    state::Aurora,
    window::{Hit, Window, frame::Part},
};

/// Something only the backend can do, asked for with a key. The tty
/// backend does it; nested, the host desktop has these keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BackendRequest {
    /// Switch to a virtual terminal, counted from 1
    SwitchVt(i32),
    Brightness(fluo_backlight::Step),
    /// A key logind would have acted on, if the compositor did not hold it
    PowerKey(PowerKey),
    /// A key that asked for `PowerKey` was released
    PowerKeyReleased(PowerKey),
    /// The lid was closed or opened, or already was closed at startup. Only
    /// the backend knows whether another screen is on.
    Lid {
        closed: bool,
    },
    /// The user stayed away long enough for a stage, or came back
    Idle {
        stage: Stage,
        idle: bool,
    },
}

/// The keys that logind handles by itself unless something holds them back
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerKey {
    Power,
    Suspend,
    Hibernate,
}

/// What the absolute positions of an event are relative to.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Positions<'a> {
    /// The panel of an output, as with a touchscreen, which turns with it
    Panel(&'a Output),
    /// An output the way it is seen, as with a window that shows it
    Upright(&'a Output),
}

impl Positions<'_> {
    fn output(&self) -> &Output {
        match self {
            Positions::Panel(output) | Positions::Upright(output) => output,
        }
    }
}

/// What is under a point of the desktop.
pub(crate) enum Target {
    /// The lock screen, the only target while the session is locked.
    Lock(WlSurface, Point<f64, Logical>),
    Layer(LayerSurface, WlSurface, Point<f64, Logical>),
    Window(Window, WlSurface, Point<f64, Logical>),
    Decoration(Window, Part),
}

impl Target {
    /// The surface that receives pointer and touch events, and its global location.
    pub(crate) fn surface(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        match self {
            Target::Lock(surface, origin)
            | Target::Layer(_, surface, origin)
            | Target::Window(_, surface, origin) => Some((surface.clone(), *origin)),
            Target::Decoration(..) => None,
        }
    }
}

impl Aurora {
    /// The window covering a whole output, drawn above the top layer.
    pub(crate) fn fullscreen_window(&self, output: &Output) -> Option<Window> {
        self.space
            .elements()
            .rev()
            .find(|window| self.output_for_window(window).as_ref() == Some(output))
            .filter(|window| window.is_fullscreen())
            .cloned()
    }

    /// Where an event with a position is on the desktop.
    fn absolute_location<B: InputBackend>(
        &self,
        event: &impl AbsolutePositionEvent<B>,
        positions: Option<Positions<'_>>,
    ) -> Option<Point<f64, Logical>> {
        let active;
        let positions = match positions {
            Some(positions) => positions,
            None => {
                active = self.active_output()?;
                Positions::Panel(&active)
            }
        };
        let output = positions.output();
        let geometry = self.output_geometry(output)?;
        let position = match positions {
            Positions::Upright(_) => event.position_transformed(geometry.size),
            Positions::Panel(_) => {
                let transform = output.current_transform();
                let panel = transform.invert().transform_size(geometry.size);
                transform.transform_point_in(event.position_transformed(panel), &panel.to_f64())
            }
        };
        Some(geometry.loc.to_f64() + position)
    }

    fn layer_target(
        &self,
        output: &Output,
        location: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<Target> {
        let origin = self.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        // layer_under only checks bounding boxes, and a layer with an open popup has one
        // that also covers the empty space between them, so check the real hit instead
        layers.iter().find_map(|layer| {
            map.layers_on(*layer).rev().find_map(|layer| {
                let loc = map.layer_geometry(layer)?.loc + origin;
                let (surface, offset) =
                    layer.surface_under(location - loc.to_f64(), WindowSurfaceType::ALL)?;
                Some(Target::Layer(
                    layer.clone(),
                    surface,
                    (loc + offset).to_f64(),
                ))
            })
        })
    }

    fn window_target(&self, location: Point<f64, Logical>) -> Option<Target> {
        let (window, origin) = self.space.element_under(location)?;
        Some(match window.hit(location - origin.to_f64())? {
            Hit::Surface(surface, offset) => {
                Target::Window(window.clone(), surface, (origin + offset).to_f64())
            }
            Hit::Decoration(part) => Target::Decoration(window.clone(), part),
        })
    }

    /// Hit test in the same front to back order the outputs are rendered in.
    pub(crate) fn target_at(&self, location: Point<f64, Logical>) -> Option<Target> {
        if self.is_locked() {
            return self.lock_target(location);
        }
        let output = self.output_at(location)?;
        let above_windows: &[Layer] = if self.fullscreen_window(&output).is_some() {
            &[Layer::Overlay]
        } else {
            &[Layer::Overlay, Layer::Top]
        };
        self.layer_target(&output, location, above_windows)
            .or_else(|| self.window_target(location))
            .or_else(|| {
                let below_windows = [Layer::Top, Layer::Bottom, Layer::Background];
                self.layer_target(&output, location, &below_windows)
            })
    }

    /// Only a libinput backend reports switches.
    fn switch_toggle<B: InputBackend>(&mut self, event: B::SwitchToggleEvent) {
        if event.switch() == Some(Switch::Lid) {
            let closed = event.state() == SwitchState::On;
            // Opening the lid is the user coming back; closing it is not
            if !closed {
                self.idle_activity(Instant::now());
            }
            self.backend_requests.push(BackendRequest::Lid { closed });
        }
    }

    /// Without `positions`, absolute ones are on the output the user is at.
    pub(crate) fn process_input<B: InputBackend>(
        &mut self,
        input: InputEvent<B>,
        positions: Option<Positions<'_>>,
    ) {
        if matches!(
            input,
            InputEvent::Keyboard { .. }
                | InputEvent::PointerMotion { .. }
                | InputEvent::PointerMotionAbsolute { .. }
                | InputEvent::PointerButton { .. }
                | InputEvent::PointerAxis { .. }
                | InputEvent::TouchDown { .. }
                | InputEvent::TouchMotion { .. }
                | InputEvent::TouchUp { .. }
        ) {
            self.idle_activity(Instant::now());
        }
        match input {
            InputEvent::Keyboard { event, .. } => self.keyboard_key::<B>(event),
            InputEvent::PointerMotion { event, .. } => self.pointer_motion_relative::<B>(event),
            InputEvent::PointerMotionAbsolute { event, .. } => {
                self.pointer_motion::<B>(event, positions)
            }
            InputEvent::PointerButton { event, .. } => self.pointer_button::<B>(event),
            InputEvent::PointerAxis { event, .. } => self.pointer_axis::<B>(event),
            InputEvent::TouchDown { event, .. } => self.touch_down::<B>(event, positions),
            InputEvent::TouchMotion { event, .. } => self.touch_motion::<B>(event, positions),
            InputEvent::TouchUp { event, .. } => self.touch_up::<B>(event),
            InputEvent::TouchFrame { .. } => self.seat.get_touch().unwrap().frame(self),
            InputEvent::TouchCancel { .. } => self.cancel_touches(),
            InputEvent::SwitchToggle { event } => self.switch_toggle::<B>(event),
            _ => {}
        }
    }
}
