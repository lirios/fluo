// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

use smithay::{
    delegate_layer_shell,
    desktop::{LayerSurface, WindowSurfaceType, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    utils::{Logical, Size},
    wayland::{
        compositor::with_states,
        shell::{
            wlr_layer::{
                Layer, LayerSurface as WlrLayerSurface, LayerSurfaceCachedState, LayerSurfaceData,
                WlrLayerShellHandler, WlrLayerShellState,
            },
            xdg::PopupSurface,
        },
    },
};

use crate::{outputs::send_scale, state::Aurora};

impl Aurora {
    pub(super) fn commit_layer_surface(&mut self, surface: &WlSurface) {
        let output = self
            .space
            .outputs()
            .find(|output| {
                layer_map_for_output(output)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned();
        if let Some(output) = output {
            let configured = with_states(surface, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .unwrap()
                    .lock()
                    .unwrap()
                    .initial_configure_sent
            });
            let mut map = layer_map_for_output(&output);
            let before = map.non_exclusive_zone();
            map.arrange();
            if !configured
                && let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            {
                send_scale(surface, output.current_scale().integer_scale());
                layer.layer_surface().send_configure();
            }
            let resized = map.non_exclusive_zone() != before;
            // The map is a lock guard that window management needs to take again
            drop(map);
            if resized {
                self.rearrange_windows();
            }
            self.refresh_layer_focus();
        }
    }

    /// Let a surface be committed after its layer role is destroyed.
    ///
    /// Smithay keeps checking the size of such a surface, whose layer state is
    /// back to the defaults, and disconnects the client. Qt does that commit when
    /// it hides or destroys a layer shell window.
    pub(super) fn pre_commit_layer_surface(&mut self, surface: &WlSurface) {
        let had_role = with_states(surface, |states| {
            states.data_map.get::<LayerSurfaceData>().is_some()
        });
        let has_role = || {
            self.layer_shell
                .layer_surfaces()
                .any(|layer| layer.wl_surface() == surface)
        };
        if had_role && !has_role() {
            // Any size passes the check, and nothing else reads it without a role
            set_requested_size(surface, (1, 1).into());
        }
    }
}

/// Set the size requested by the client of a layer surface, until it asks for another.
fn set_requested_size(surface: &WlSurface, size: Size<i32, Logical>) {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<LayerSurfaceCachedState>()
            .pending()
            .size = size;
    });
}

impl WlrLayerShellHandler for Aurora {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        // Drop the size left over from a previous role, if any
        set_requested_size(surface.wl_surface(), Default::default());

        let Some(output) = output
            .as_ref()
            .and_then(Output::from_resource)
            .filter(|output| self.output_geometry(output).is_some())
            .or_else(|| self.active_output())
        else {
            return;
        };
        if let Err(error) =
            layer_map_for_output(&output).map_layer(&LayerSurface::new(surface, namespace))
        {
            eprintln!("Could not map layer surface: {error}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        for output in self.space.outputs().cloned().collect::<Vec<_>>() {
            let mut map = layer_map_for_output(&output);
            let layer = map
                .layers()
                .find(|layer| layer.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = layer {
                map.unmap_layer(&layer);
            }
        }
        self.rearrange_windows();
        self.refresh_layer_focus();
        let focus = self.seat.get_keyboard().unwrap().current_focus();
        if focus.is_some_and(|focus| focus == *surface.wl_surface()) {
            self.focus_topmost();
        }
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        self.unconstrain_popup(&popup);
        if let Some((_, seat, serial)) = self
            .pending_popup_grab
            .take_if(|(pending, ..)| *pending == popup)
        {
            self.start_popup_grab(popup, seat, serial);
        }
    }
}

delegate_layer_shell!(Aurora);
