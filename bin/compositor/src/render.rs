// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What is drawn on the output, front to back.

use std::time::{Duration, Instant};

use smithay::{
    backend::renderer::{
        element::{
            AsRenderElements, Kind,
            memory::MemoryRenderBufferRenderElement,
            render_elements,
            solid::SolidColorRenderElement,
            surface::WaylandSurfaceRenderElement,
            surface::render_elements_from_surface_tree,
            utils::{Relocate, RelocateRenderElement, RescaleRenderElement},
        },
        gles::GlesRenderer,
    },
    desktop::{layer_map_for_output, utils::send_frames_surface_tree},
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Point, Rectangle, Scale},
    wayland::{compositor::with_states, shell::wlr_layer::Layer},
};

use crate::{cursor::Cursors, state::Aurora, window::Window};

render_elements! {
    pub(crate) WindowElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
}

render_elements! {
    pub(crate) OutputElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
    Window=WindowElement,
    Animated=RelocateRenderElement<RescaleRenderElement<WindowElement>>,
}

impl Aurora {
    /// Windows being minimized or restored, front to back.
    fn animated_windows(&self) -> Vec<Window> {
        let restoring = self.space.elements().rev();
        let minimizing = self
            .windows
            .iter()
            .rev()
            .filter(|window| window.state().minimized);
        restoring
            .chain(minimizing)
            .filter(|window| window.state().animation.is_some())
            .cloned()
            .collect()
    }

    fn animated_elements(
        &self,
        renderer: &mut GlesRenderer,
        window: &Window,
        scale: Scale<f64>,
        now: Instant,
    ) -> Vec<OutputElement> {
        let (animation, minimized, hidden_at) = {
            let state = window.state();
            (state.animation, state.minimized, state.hidden_at)
        };
        let location = if minimized {
            Some(hidden_at)
        } else {
            self.space.element_location(window)
        };
        let (Some(animation), Some(location)) = (animation, location) else {
            return Vec::new();
        };
        let outer = window.insets().outer(window.content());
        let frame = animation.frame(Rectangle::new(location, outer.size), now);

        // Draw at the usual place, then shrink around the top left corner and move
        let output_origin = self.output_geometry().unwrap_or_default().loc;
        let top_left = (location - output_origin)
            .to_f64()
            .to_physical(scale)
            .to_i32_round();
        let offset = (frame.location - location.to_f64())
            .to_physical(scale)
            .to_i32_round();
        window
            .render_elements(
                renderer,
                location - outer.loc - output_origin,
                scale,
                frame.alpha,
            )
            .into_iter()
            .map(|element| {
                let element = RescaleRenderElement::from_element(element, top_left, frame.scale);
                RelocateRenderElement::from_element(element, offset, Relocate::Relative).into()
            })
            .collect()
    }

    /// The cursor surface and drag icon, with where to draw them.
    fn pointer_surfaces(&self) -> Vec<(WlSurface, Point<i32, Logical>)> {
        let pointer = self.seat.get_pointer().unwrap();
        let location = pointer.current_location().to_i32_round();
        let mut surfaces = Vec::new();
        if let CursorImageStatus::Surface(surface) = &self.cursor_status
            && self.pointer.cursor.is_none()
            && surface.alive()
        {
            let hotspot = with_states(surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .map(|data| data.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
            surfaces.push((surface.clone(), location - hotspot));
        }
        if let Some(icon) = self.dnd_icon.as_ref().filter(|icon| icon.alive()) {
            surfaces.push((icon.clone(), location));
        }
        surfaces
    }

    /// The named cursor to show, if the cursor is not a client's surface:
    /// the compositor's own, then the one a client named.
    pub(crate) fn named_cursor(&self) -> Option<CursorIcon> {
        match (self.pointer.cursor, &self.cursor_status) {
            (Some(icon), _) => Some(icon),
            (None, CursorImageStatus::Named(icon)) => Some(*icon),
            (None, CursorImageStatus::Surface(surface)) if !surface.alive() => {
                Some(CursorIcon::Default)
            }
            (None, CursorImageStatus::Surface(_) | CursorImageStatus::Hidden) => None,
        }
    }

    /// The named cursor, drawn by Fluo. Cursor surfaces are drawn with the
    /// rest of the output.
    pub(crate) fn cursor_elements(
        &self,
        renderer: &mut GlesRenderer,
        output: &Output,
        cursors: &mut Cursors,
    ) -> Vec<OutputElement> {
        let Some(icon) = self.named_cursor() else {
            return Vec::new();
        };
        let image = cursors.image(icon);
        let scale = Scale::from(output.current_scale().fractional_scale());
        let output_origin = self.output_geometry().unwrap_or_default().loc;
        let pointer = self.seat.get_pointer().unwrap();
        let location = (pointer.current_location().to_i32_round() - image.hotspot - output_origin)
            .to_f64()
            .to_physical(scale);
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location,
            &image.buffer,
            None,
            None,
            None,
            Kind::Cursor,
        ) {
            Ok(element) => vec![element.into()],
            Err(error) => {
                eprintln!("Could not draw the cursor: {error}");
                Vec::new()
            }
        }
    }

    pub(crate) fn output_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> Vec<OutputElement> {
        let now = Instant::now();
        self.finish_animations(now);
        for window in self.space.elements() {
            window.update_decoration();
        }

        let scale = Scale::from(output.current_scale().fractional_scale());
        let output_origin = self.output_geometry().unwrap_or_default().loc;
        let mut elements = Vec::new();
        for (surface, location) in self.pointer_surfaces() {
            let location = (location - output_origin)
                .to_f64()
                .to_physical(scale)
                .to_i32_round();
            elements.extend(render_elements_from_surface_tree::<_, OutputElement>(
                renderer,
                &surface,
                location,
                scale,
                1.0,
                Kind::Cursor,
            ));
        }

        // Nothing of the session is drawn, even while there is no lock surface
        if self.is_locked() {
            if let Some(surface) = self.lock_surface() {
                elements.extend(render_elements_from_surface_tree::<_, OutputElement>(
                    renderer,
                    &surface,
                    (0, 0),
                    scale,
                    1.0,
                    Kind::Unspecified,
                ));
            }
            return elements;
        }

        // Animated windows pass over the panels to reach their icon
        let animated: Vec<_> = self
            .animated_windows()
            .iter()
            .flat_map(|window| self.animated_elements(renderer, window, scale, now))
            .collect();

        let map = layer_map_for_output(output);
        let layers = |renderer: &mut GlesRenderer, layer: Layer| -> Vec<OutputElement> {
            map.layers_on(layer)
                .rev()
                .filter_map(|surface| Some((surface, map.layer_geometry(surface)?)))
                .flat_map(|(surface, geometry)| {
                    AsRenderElements::<GlesRenderer>::render_elements::<OutputElement>(
                        surface,
                        renderer,
                        geometry.loc.to_f64().to_physical(scale).to_i32_round(),
                        scale,
                        1.0,
                    )
                })
                .collect()
        };

        let fullscreen = self.fullscreen_window();
        elements.extend(layers(renderer, Layer::Overlay));
        elements.extend(animated);
        if fullscreen.is_none() {
            elements.extend(layers(renderer, Layer::Top));
        }
        for window in self.space.elements().rev() {
            if window.state().animation.is_some() {
                continue;
            }
            let Some(location) = self.space.element_location(window) else {
                continue;
            };
            let origin = location - window.insets().outer(window.content()).loc - output_origin;
            elements.extend(
                window
                    .render_elements(renderer, origin, scale, 1.0)
                    .into_iter()
                    .map(OutputElement::from),
            );
        }
        if fullscreen.is_some() {
            elements.extend(layers(renderer, Layer::Top));
        }
        elements.extend(layers(renderer, Layer::Bottom));
        elements.extend(layers(renderer, Layer::Background));
        elements
    }

    /// What shows where nothing is drawn.
    pub(crate) fn clear_color(&self) -> [f32; 4] {
        if self.is_locked() {
            [0.0, 0.0, 0.0, 1.0]
        } else {
            [0.08, 0.09, 0.13, 1.0]
        }
    }

    /// Tell visible clients that they may draw their next frame.
    pub(crate) fn send_frames(&self, output: &Output, time: Duration) {
        for (surface, _) in self.pointer_surfaces() {
            send_frames_surface_tree(&surface, output, time, None, |_, _| Some(output.clone()));
        }
        if self.is_locked() {
            if let Some(surface) = self.lock_surface() {
                send_frames_surface_tree(&surface, output, time, None, |_, _| Some(output.clone()));
            }
            return;
        }
        for window in self.space.elements() {
            window.send_frame(output, time);
        }
        for layer in layer_map_for_output(output).layers() {
            layer.send_frame(output, time, None, |_, _| Some(output.clone()));
        }
    }
}
