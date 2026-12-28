// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Window management policy: mapping, focus, stacking, placement and window states.

use std::time::Instant;

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{PopupManager, WindowSurfaceType, find_popup_root_surface, layer_map_for_output},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, SERIAL_COUNTER, Size},
    wayland::{
        compositor::{get_parent, with_states},
        shell::wlr_layer::{KeyboardInteractivity, Layer as WlrLayer, LayerSurfaceCachedState},
    },
};

use super::{Layout, Restore, Window, WindowId, animation::Animation};
use crate::state::Aurora;

const CASCADE_STEP: i32 = 28;
const CASCADE_COUNT: usize = 8;

/// Keep enough of a window's top inside `area` that it can still be grabbed.
pub(crate) fn clamp_location(
    location: Point<i32, Logical>,
    size: Size<i32, Logical>,
    area: Rectangle<i32, Logical>,
) -> Point<i32, Logical> {
    const VISIBLE: i32 = 48;
    let min_x = area.loc.x - (size.w - VISIBLE).max(0);
    let max_x = (area.loc.x + area.size.w - VISIBLE).max(min_x);
    let max_y = (area.loc.y + area.size.h - VISIBLE).max(area.loc.y);
    (
        location.x.clamp(min_x, max_x),
        location.y.clamp(area.loc.y, max_y),
    )
        .into()
}

/// The rectangle a window with `layout` occupies in `work_area`.
fn layout_area(
    layout: Layout,
    work_area: Rectangle<i32, Logical>,
) -> Option<Rectangle<i32, Logical>> {
    let half = work_area.size.w / 2;
    match layout {
        Layout::Floating => None,
        Layout::Maximized => Some(work_area),
        Layout::TiledLeft => Some(Rectangle::new(
            work_area.loc,
            (half, work_area.size.h).into(),
        )),
        Layout::TiledRight => Some(Rectangle::new(
            work_area.loc + Point::from((half, 0)),
            (work_area.size.w - half, work_area.size.h).into(),
        )),
    }
}

/// The visible layer surface of an output that wants the keyboard for itself.
fn exclusive_layer_on(output: &Output) -> Option<WlSurface> {
    let map = layer_map_for_output(output);
    [WlrLayer::Overlay, WlrLayer::Top]
        .into_iter()
        .find_map(|layer| {
            map.layers_on(layer).rev().find_map(|surface| {
                let wl_surface = surface.wl_surface();
                let interactivity = with_states(wl_surface, |states| {
                    states
                        .cached_state
                        .get::<LayerSurfaceCachedState>()
                        .current()
                        .keyboard_interactivity
                });
                let visible =
                    with_renderer_surface_state(wl_surface, |state| state.buffer().is_some())
                        .unwrap_or(false);
                (visible && interactivity == KeyboardInteractivity::Exclusive)
                    .then(|| wl_surface.clone())
            })
        })
}

impl Aurora {
    pub(crate) fn window_for(&self, surface: &WlSurface) -> Option<Window> {
        self.windows
            .iter()
            .find(|window| window.surface().as_ref() == Some(surface))
            .cloned()
    }

    pub(crate) fn window_by_id(&self, id: WindowId) -> Option<Window> {
        self.windows
            .iter()
            .find(|window| window.id() == id)
            .cloned()
    }

    /// The window that owns `surface`, which may be a subsurface or popup of it.
    pub(crate) fn window_for_descendant(&self, surface: &WlSurface) -> Option<Window> {
        let mut root = surface.clone();
        while let Some(parent) = get_parent(&root) {
            root = parent;
        }
        if let Some(popup) = self.popups.find_popup(&root) {
            root = find_popup_root_surface(&popup).ok()?;
        }
        self.window_for(&root)
    }

    pub(crate) fn active_window(&self) -> Option<Window> {
        self.windows
            .iter()
            .rev()
            .find(|window| window.is_activated())
            .cloned()
    }

    /// Move a mapped window without changing the stacking order.
    pub(crate) fn move_window(&mut self, window: &Window, location: Point<i32, Logical>) {
        if window.state().minimized {
            // This is where it comes back
            window.update_state(|state| state.hidden_at = location);
            return;
        }
        if self.space.element_location(window).is_none() {
            return;
        }
        // Mapping puts a window on top, so put back the ones that were above it
        let above: Vec<_> = self
            .space
            .elements()
            .skip_while(|other| *other != window)
            .skip(1)
            .cloned()
            .collect();
        self.space.map_element(window.clone(), location, false);
        let insets = window.insets();
        window.set_position(location + Point::from((insets.side, insets.top)));
        for other in above {
            self.space.raise_element(&other, false);
        }
    }

    /// Raise a window and, above it, its dialogs.
    pub(crate) fn raise_window(&mut self, window: &Window) {
        self.space.raise_element(window, false);
        let children: Vec<_> = self
            .space
            .elements()
            .filter(|child| child.is_child_of(window))
            .cloned()
            .collect();
        for child in children {
            self.raise_window(&child);
        }
    }

    /// Send keyboard focus to `surface`, unless the lock screen or an exclusive
    /// layer surface holds it.
    pub(crate) fn set_keyboard_focus(&mut self, surface: Option<WlSurface>) {
        if self.is_locked() || self.exclusive_layer().is_some() {
            return;
        }
        let keyboard = self.seat.get_keyboard().unwrap();
        keyboard.set_focus(self, surface, SERIAL_COUNTER.next_serial());
        // Smithay does not report that the focus went away
        if keyboard.current_focus().is_none() {
            self.update_activation(None);
            self.wlr_toplevel_sync_all();
        }
    }

    /// Raise, restore and focus a window, and record it as the most recently used.
    pub(crate) fn activate_window(&mut self, window: &Window) {
        self.show_window(window);
        if let Some(index) = self.windows.iter().position(|other| other == window) {
            let window = self.windows.remove(index);
            self.windows.push(window);
        }
    }

    /// Like [`Self::activate_window`], but leaves the usage order alone. Returns the
    /// windows that were minimized until now.
    pub(crate) fn show_window(&mut self, window: &Window) -> Vec<Window> {
        if !window.state().mapped {
            return Vec::new();
        }
        // A dialog comes back with its parents, and a window with its dialogs
        let mut family = self.ancestors(window);
        family.reverse();
        family.push(window.clone());
        family.extend(self.descendants(window));
        family.retain(|member| member.state().minimized);
        for member in &family {
            self.unhide_window(member);
        }
        self.raise_window(window);
        self.set_keyboard_focus(window.surface());
        self.wlr_toplevel_sync_all();
        family
    }

    fn unhide_window(&mut self, window: &Window) {
        window.update_state(|state| state.minimized = false);
        let mut location = window.state().hidden_at;
        // The output or the panels may have changed in the meantime
        let size = window.insets().outer(window.content()).size;
        if let Some(area) = self
            .output_for_rect(Rectangle::new(location, size))
            .and_then(|output| self.work_area(&output))
        {
            location = clamp_location(location, size, area);
        }
        self.space.map_element(window.clone(), location, false);
        self.reapply_arrangement(window);
        let previous = window.state().animation;
        self.animate_window(window, false, previous);
    }

    /// Where the task bar of an output shows a window, if it does.
    fn icon_on(&self, window: &Window, output: &Output) -> Option<Rectangle<i32, Logical>> {
        let origin = self.output_geometry(output)?.loc;
        let map = layer_map_for_output(output);
        window.state().icons.iter().find_map(|icon| {
            let layer = map.layer_for_surface(&icon.surface, WindowSurfaceType::TOPLEVEL)?;
            let location = origin + map.layer_geometry(layer)?.loc + icon.rect.loc;
            Some(Rectangle::new(location, icon.rect.size))
        })
    }

    /// Where a window goes when it is minimized, and comes back from: its icon
    /// in the task bar of its own output, whichever one was clicked, so that it
    /// does not cross outputs. Or else in any, or the bottom of its output.
    pub(crate) fn icon_area(&self, window: &Window) -> Rectangle<i32, Logical> {
        let own = self.output_for_window(window);
        let on_panel = own
            .iter()
            .chain(self.space.outputs())
            .find_map(|output| self.icon_on(window, output));
        on_panel.unwrap_or_else(|| {
            const SIZE: i32 = 48;
            let output = own
                .and_then(|output| self.output_geometry(&output))
                .unwrap_or_default();
            let location =
                output.loc + Point::from(((output.size.w - SIZE) / 2, output.size.h - SIZE));
            Rectangle::new(location, (SIZE, SIZE).into())
        })
    }

    fn animate_window(&mut self, window: &Window, minimizing: bool, previous: Option<Animation>) {
        let icon = self.icon_area(window);
        let animation = Animation::new(minimizing, icon, previous, Instant::now());
        window.update_state(|state| state.animation = Some(animation));
    }

    pub(crate) fn finish_animations(&mut self, now: Instant) {
        for window in &self.windows {
            window.update_state(|state| {
                state
                    .animation
                    .take_if(|animation| animation.is_finished(now));
            });
        }
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.windows
            .iter()
            .any(|window| window.state().animation.is_some())
    }

    pub(crate) fn parent_of(&self, window: &Window) -> Option<Window> {
        self.windows
            .iter()
            .find(|parent| window.is_child_of(parent))
            .cloned()
    }

    /// The parents of a window, nearest first.
    fn ancestors(&self, window: &Window) -> Vec<Window> {
        std::iter::successors(self.parent_of(window), |parent| self.parent_of(parent)).collect()
    }

    /// The dialogs of a window and theirs, parents before children.
    fn descendants(&self, window: &Window) -> Vec<Window> {
        self.windows
            .iter()
            .filter(|child| child.is_child_of(window))
            .flat_map(|child| {
                let mut family = vec![child.clone()];
                family.extend(self.descendants(child));
                family
            })
            .collect()
    }

    /// Mark the window owning the keyboard focus as active.
    pub(crate) fn update_activation(&mut self, focused: Option<&WlSurface>) {
        // Menus and launchers of the shell only borrow the keyboard: the window
        // in use stays active
        if focused.is_some_and(|surface| self.is_layer_popup(surface)) {
            return;
        }
        let active = focused.and_then(|surface| self.window_for_descendant(surface));
        for window in &self.windows {
            let activated = active.as_ref() == Some(window);
            window.set_activated_state(activated);
            window.configure();
        }
    }

    /// Focus the topmost visible window, if any.
    pub(crate) fn focus_topmost(&mut self) {
        let topmost = self.space.elements().next_back().cloned();
        match topmost {
            Some(window) => self.activate_window(&window),
            None => self.set_keyboard_focus(None),
        }
    }

    /// The layer surface that holds the keyboard, on the output the user is at
    /// if there is one.
    fn exclusive_layer(&self) -> Option<WlSurface> {
        let active = self.active_output()?;
        exclusive_layer_on(&active).or_else(|| {
            self.space
                .outputs()
                .filter(|output| **output != active)
                .find_map(exclusive_layer_on)
        })
    }

    /// Give exclusive layer surfaces the keyboard, and take it back once they are gone.
    pub(crate) fn refresh_layer_focus(&mut self) {
        if self.is_locked() {
            return;
        }
        let keyboard = self.seat.get_keyboard().unwrap();
        if let Some(surface) = self.exclusive_layer() {
            if keyboard.current_focus().as_ref() != Some(&surface) {
                keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
            }
            self.layer_has_focus = true;
        } else if std::mem::take(&mut self.layer_has_focus) {
            self.focus_topmost();
        }
    }

    fn is_layer_popup(&self, surface: &WlSurface) -> bool {
        self.popups
            .find_popup(surface)
            .and_then(|popup| find_popup_root_surface(&popup).ok())
            .is_some_and(|root| self.is_layer_surface(&root))
    }

    /// Whether `surface` is a layer surface that is still mapped.
    pub(crate) fn is_layer_surface(&self, surface: &WlSurface) -> bool {
        self.space.outputs().any(|output| {
            layer_map_for_output(output)
                .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .is_some()
        })
    }

    /// React to a commit by a window that has been told its initial configuration.
    pub(crate) fn window_commit(&mut self, window: &Window) {
        let has_buffer = window
            .surface()
            .and_then(|surface| {
                with_renderer_surface_state(&surface, |state| state.buffer().is_some())
            })
            .unwrap_or(false);
        let mapped = window.state().mapped;
        match (mapped, has_buffer) {
            (false, true) => self.map_window(window),
            (true, false) => self.unmap_window(window),
            (true, true) => self.apply_resize_anchor(window),
            (false, false) => {}
        }
    }

    fn map_window(&mut self, window: &Window) {
        let Some(output) = self.output_for_window(window) else {
            return;
        };
        let Some(area) = self.work_area(&output) else {
            return;
        };
        let size = window.insets().outer(window.content()).size;
        let parent = self.parent_of(window).and_then(|parent| {
            if parent.state().minimized {
                let size = parent.insets().outer(parent.content()).size;
                Some(Rectangle::new(parent.state().hidden_at, size))
            } else {
                self.space.element_geometry(&parent)
            }
        });
        let location = match parent {
            // Dialogs are centered on their parent
            Some(parent) => {
                parent.loc
                    + Point::from(((parent.size.w - size.w) / 2, (parent.size.h - size.h) / 2))
            }
            None => {
                let others = self
                    .space
                    .elements()
                    .filter(|other| self.output_for_window(other).as_ref() == Some(&output));
                let step = (others.count() % CASCADE_COUNT) as i32 + 1;
                area.loc + Point::from((step * CASCADE_STEP, step * CASCADE_STEP))
            }
        };
        let location = clamp_location(location, size, area);

        window.update_state(|state| {
            state.mapped = true;
            // A window may start maximized or fullscreen; this is where it floats later
            if state.restore.is_none() {
                state.restore = Some(Restore {
                    location,
                    size: (0, 0).into(),
                });
            }
        });
        let start = match self.output_geometry(&output) {
            Some(output) if window.is_fullscreen() => output.loc,
            _ => layout_area(window.state().layout, area).map_or(location, |area| area.loc),
        };
        self.space.map_element(window.clone(), start, false);
        self.activate_window(window);
    }

    fn unmap_window(&mut self, window: &Window) {
        let was_active = window.is_activated();
        self.space.unmap_elem(window);
        window.update_state(|state| {
            // Task bars keep their entry, so they will not send the icon again
            let listing = state.listing.take();
            let icons = std::mem::take(&mut state.icons);
            *state = Default::default();
            state.listing = listing;
            state.icons = icons;
        });
        if was_active {
            self.focus_topmost();
        }
    }

    /// Forget a destroyed toplevel.
    pub(crate) fn remove_window(&mut self, window: &Window) {
        let was_active = window.is_activated();
        self.space.unmap_elem(window);
        self.windows.retain(|other| other != window);
        self.switcher = None;
        if was_active {
            self.focus_topmost();
        }
    }

    pub(crate) fn close_window(&mut self, window: &Window) {
        window.close();
    }

    /// Minimize a window together with its dialogs.
    pub(crate) fn minimize_window(&mut self, window: &Window) {
        if !window.state().mapped || window.state().minimized {
            return;
        }
        let mut family = self.descendants(window);
        family.push(window.clone());
        let was_active = family.iter().any(Window::is_activated);
        for member in &family {
            if member.state().mapped && !member.state().minimized {
                let previous = member.state().animation;
                self.hide_window(member);
                self.animate_window(member, true, previous);
            }
        }
        if was_active {
            self.focus_topmost();
        }
        self.wlr_toplevel_sync_all();
    }

    /// Take a window off the screen without moving the focus elsewhere.
    pub(crate) fn hide_window(&mut self, window: &Window) {
        if !window.state().mapped || window.state().minimized {
            return;
        }
        // An open menu would otherwise keep the keyboard
        if let Some(surface) = window.surface() {
            for (popup, _) in PopupManager::popups_for_surface(&surface) {
                if let Err(error) = PopupManager::dismiss_popup(&surface, &popup) {
                    eprintln!("Could not dismiss popup: {error}");
                }
            }
        }
        let location = self.space.element_location(window);
        window.update_state(|state| {
            state.minimized = true;
            state.animation = None;
            state.hovered = None;
            state.pressed = None;
            state.hidden_at = location.unwrap_or_default();
        });
        self.space.unmap_elem(window);
    }

    /// Record the floating geometry before it is replaced by another arrangement.
    fn save_floating_geometry(&mut self, window: &Window) {
        if window.state().layout != Layout::Floating || window.is_fullscreen() {
            return;
        }
        let location = if window.state().minimized {
            Some(window.state().hidden_at)
        } else {
            self.space.element_location(window)
        };
        if let Some(location) = location {
            let size = window.content().size;
            window.update_state(|state| state.restore = Some(Restore { location, size }));
        }
    }

    pub(crate) fn set_layout(&mut self, window: &Window, layout: Layout) {
        if window.state().layout != layout {
            // From where it is before it is arranged differently
            let output = self.output_for_window(window);
            self.save_floating_geometry(window);
            window.update_state(|state| state.layout = layout);
            self.apply_layout(window, output);
        }
        self.wlr_toplevel_sync(window);
    }

    pub(crate) fn toggle_maximized(&mut self, window: &Window) {
        let layout = match window.state().layout {
            Layout::Maximized => Layout::Floating,
            _ => Layout::Maximized,
        };
        self.set_layout(window, layout);
    }

    /// `wanted` is the output to cover, or nothing for the one the window is on.
    pub(crate) fn set_fullscreen(
        &mut self,
        window: &Window,
        fullscreen: bool,
        wanted: Option<Output>,
    ) {
        let current = self.output_for_window(window);
        let output = wanted
            .filter(|output| fullscreen && self.output_geometry(output).is_some())
            .or_else(|| current.clone());
        if window.is_fullscreen() != fullscreen || output != current {
            if fullscreen {
                self.save_floating_geometry(window);
            }
            window.set_fullscreen_state(fullscreen);
            self.apply_layout(window, output);
            if fullscreen && window.state().mapped && !window.state().minimized {
                self.activate_window(window);
            }
        }
        self.wlr_toplevel_sync(window);
    }

    /// Recompute the geometry of a window that is not floating. A floating window
    /// keeps whatever the user gave it.
    pub(crate) fn reapply_arrangement(&mut self, window: &Window) {
        if window.is_fullscreen() || window.state().layout != Layout::Floating {
            let output = self.output_for_window(window);
            self.apply_layout(window, output);
        }
    }

    /// Configure and position a window according to its layout and fullscreen
    /// state, on `target`.
    fn apply_layout(&mut self, window: &Window, target: Option<Output>) {
        let Some(target) = target else {
            return;
        };
        let (Some(output), Some(work_area)) =
            (self.output_geometry(&target), self.work_area(&target))
        else {
            return;
        };
        if !window.state().mapped {
            // It is given the size for this one, so it has to open there
            window.update_state(|state| state.wanted_output = Some(target.downgrade()));
        }
        let fullscreen = window.is_fullscreen();
        let (layout, restore) = {
            let state = window.state();
            (state.layout, state.restore)
        };
        let insets = window.pending_insets();
        let (size, location) = if fullscreen {
            (Some(output.size), Some(output.loc))
        } else if let Some(area) = layout_area(layout, work_area) {
            (Some(insets.content_size(area.size)), Some(area.loc))
        } else {
            // A zero size lets the client pick one
            let size = restore
                .map(|restore| restore.size)
                .filter(|size| size.w > 0);
            let location = restore.map(|restore| {
                let size = size.unwrap_or_default();
                // It may have filled another output than the one it goes back to
                let area = self
                    .output_for_rect(Rectangle::new(restore.location, size))
                    .and_then(|output| self.work_area(&output))
                    .unwrap_or(work_area);
                clamp_location(restore.location, size, area)
            });
            (size, location)
        };

        if fullscreen || layout != Layout::Floating {
            window.update_state(|state| state.resize = None);
        }
        window.set_size(size);
        window.set_layout_state(layout);
        window.configure();
        if let Some(location) = location {
            self.move_window(window, location);
        }
    }

    /// Rearrange windows after the outputs or the reserved areas changed.
    pub(crate) fn rearrange_windows(&mut self) {
        for window in self.space.elements().cloned().collect::<Vec<_>>() {
            let output = self.output_for_window(&window);
            let Some(area) = output.as_ref().and_then(|output| self.work_area(output)) else {
                continue;
            };
            if window.is_fullscreen() || window.state().layout != Layout::Floating {
                self.apply_layout(&window, output);
            } else if let Some(geometry) = self.space.element_geometry(&window) {
                let location = clamp_location(geometry.loc, geometry.size, area);
                self.move_window(&window, location);
            }
        }
    }

    fn apply_resize_anchor(&mut self, window: &Window) {
        let Some(anchor) = window.state().resize else {
            return;
        };
        if let Some(mut location) = self.space.element_location(window) {
            let size = window.insets().outer(window.content()).size;
            if anchor.edges.left {
                location.x = anchor.right - size.w;
            }
            if anchor.edges.top {
                location.y = anchor.bottom - size.h;
            }
            self.move_window(window, location);
        }
        if anchor.finished && window.is_resize_committed() {
            window.update_state(|state| state.resize = None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new((0, 0).into(), (1281, 720).into())
    }

    #[test]
    fn tiled_halves_cover_the_work_area() {
        let left = layout_area(Layout::TiledLeft, area()).unwrap();
        let right = layout_area(Layout::TiledRight, area()).unwrap();
        assert_eq!(left.size.w + right.size.w, 1281);
        assert_eq!(right.loc.x, left.size.w);
        assert_eq!(layout_area(Layout::Floating, area()), None);
    }

    #[test]
    fn clamping_keeps_the_titlebar_reachable() {
        let size = (400, 300).into();
        assert_eq!(
            clamp_location((100, -50).into(), size, area()),
            (100, 0).into()
        );
        assert_eq!(
            clamp_location((5000, 5000).into(), size, area()),
            (1281 - 48, 720 - 48).into()
        );
        assert_eq!(
            clamp_location((-5000, 10).into(), size, area()),
            (48 - 400, 10).into()
        );
    }
}
