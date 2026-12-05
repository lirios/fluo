// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    },
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::shell::wlr_layer::Layer,
};

use crate::state::Aurora;

impl Aurora {
    fn layer_at(
        &self,
        location: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(LayerSurface, Point<i32, Logical>)> {
        let output = self.space.outputs().next()?;
        let origin = self.space.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        // layer_under only checks bounding boxes, and a layer with an open popup has one
        // that also covers the empty space between them, so check the real hit instead
        layers.iter().find_map(|layer| {
            map.layers_on(*layer).rev().find_map(|surface| {
                let loc = map.layer_geometry(surface)?.loc + origin;
                surface.surface_under(location - loc.to_f64(), WindowSurfaceType::ALL)?;
                Some((surface.clone(), loc))
            })
        })
    }

    fn surface_under(
        &self,
        location: Point<f64, Logical>,
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        let from_layer = |(layer, origin): (LayerSurface, Point<i32, Logical>)| {
            layer
                .surface_under(location - origin.to_f64(), WindowSurfaceType::ALL)
                .map(|(surface, offset)| (surface, (origin + offset).to_f64()))
        };
        self.layer_at(location, &[Layer::Overlay, Layer::Top])
            .and_then(from_layer)
            .or_else(|| {
                self.space
                    .element_under(location)
                    .and_then(|(window, origin)| {
                        window
                            .surface_under(location - origin.to_f64(), WindowSurfaceType::ALL)
                            .map(|(surface, offset)| (surface, (origin + offset).to_f64()))
                    })
            })
            .or_else(|| {
                self.layer_at(location, &[Layer::Bottom, Layer::Background])
                    .and_then(from_layer)
            })
    }

    pub(crate) fn process_input<B: InputBackend>(&mut self, input: InputEvent<B>) {
        let keyboard = self.seat.get_keyboard().unwrap();
        let pointer = self.seat.get_pointer().unwrap();

        match input {
            InputEvent::Keyboard { event, .. } => {
                keyboard.input::<(), _>(
                    self,
                    event.key_code(),
                    event.state(),
                    SERIAL_COUNTER.next_serial(),
                    event.time_msec(),
                    |_, _, _| FilterResult::Forward,
                );
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let Some(geometry) = self
                    .space
                    .outputs()
                    .next()
                    .and_then(|output| self.space.output_geometry(output))
                else {
                    return;
                };
                let location = event.position_transformed(geometry.size) + geometry.loc.to_f64();
                let focus = self.surface_under(location);
                pointer.motion(
                    self,
                    focus,
                    &MotionEvent {
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerButton { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let state = event.state();
                let top_layer =
                    self.layer_at(pointer.current_location(), &[Layer::Overlay, Layer::Top]);
                if state == ButtonState::Pressed && !pointer.is_grabbed() {
                    if let Some((layer, _)) = top_layer {
                        if layer.can_receive_keyboard_focus() {
                            keyboard.set_focus(self, Some(layer.wl_surface().clone()), serial);
                        }
                    } else {
                        let window = self
                            .space
                            .element_under(pointer.current_location())
                            .map(|(window, _)| window.clone());
                        if let Some(window) = &window {
                            self.space.raise_element(window, true);
                        }
                        for window in self.space.elements() {
                            if let Some(toplevel) = window.toplevel() {
                                toplevel.send_pending_configure();
                            }
                        }
                        let focus = window.and_then(|window| {
                            window
                                .toplevel()
                                .map(|toplevel| toplevel.wl_surface().clone())
                        });
                        keyboard.set_focus(self, focus, serial);
                    }
                }
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state,
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event, .. } => {
                let source = event.source();
                let mut frame = AxisFrame::new(event.time_msec()).source(source);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let discrete = event.amount_v120(axis);
                    let amount = event
                        .amount(axis)
                        .unwrap_or_else(|| discrete.unwrap_or(0.0) / 8.0);
                    if amount != 0.0 {
                        frame = frame.value(axis, amount);
                        if let Some(discrete) = discrete {
                            frame = frame.v120(axis, discrete as i32);
                        }
                    } else if source == AxisSource::Finger && event.amount(axis).is_some() {
                        frame = frame.stop(axis);
                    }
                }
                pointer.axis(self, frame);
                pointer.frame(self);
            }
            _ => {}
        }
    }
}
