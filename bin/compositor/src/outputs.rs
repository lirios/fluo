// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The screens that are plugged in, where they are on the desktop, and which
//! one the user is at. See docs/architecture/outputs.md.
//!
//! A backend adds, removes and changes screens, and then calls
//! [`Aurora::layout_screens`], which makes everything else follow.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use smithay::{
    desktop::{layer_map_for_output, utils::with_surfaces_surface_tree},
    output::{Mode, Output, Scale as OutputScale},
    reexports::wayland_server::{
        DisplayHandle, backend::GlobalId, protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle, Size, Transform},
    wayland::compositor::send_surface_state,
};

use crate::{
    state::Aurora,
    window::{Layout, Window},
};

/// How long a screen that went away is still announced, so that clients
/// racing with it do not get a protocol error.
const GLOBAL_REMOVAL_DELAY: Duration = Duration::from_secs(10);

/// Scales beyond these leave nothing to see
pub(crate) const SCALES: std::ops::RangeInclusive<f64> = 0.25..=10.0;
/// The largest width or height of a mode
pub(crate) const MAX_SIZE: i32 = 16384;

/// A screen that is plugged in, whether it is on or not.
pub(crate) struct Screen {
    /// Named after the connector, which tells screens apart
    pub(crate) output: Output,
    /// The serial number of the monitor. The output has its make and model.
    pub(crate) serial: Option<String>,
    /// Where it was put, or nothing to have it placed next to the others
    pub(crate) position: Option<Point<i32, Logical>>,
    pub(crate) enabled: bool,
    /// Announces it to clients while it is on
    global: Option<GlobalId>,
}

impl Screen {
    pub(crate) fn new(output: Output, serial: Option<String>) -> Self {
        Self {
            output,
            serial,
            position: None,
            enabled: true,
            global: None,
        }
    }
}

/// How a screen is set up, which clients can change.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScreenState {
    pub(crate) name: String,
    pub(crate) enabled: bool,
    pub(crate) mode: Option<Mode>,
    /// See [`Screen::position`]
    pub(crate) position: Option<Point<i32, Logical>>,
    pub(crate) transform: Transform,
    pub(crate) scale: f64,
}

impl ScreenState {
    pub(crate) fn of(screen: &Screen) -> Self {
        let output = &screen.output;
        Self {
            name: output.name(),
            enabled: screen.enabled,
            mode: output.current_mode(),
            position: screen.position,
            transform: output.current_transform(),
            scale: output.current_scale().fractional_scale(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Screens {
    /// The most important first
    list: Vec<Screen>,
    /// The screens that are on, where the last layout put them
    shown: Vec<(Output, Rectangle<i32, Logical>)>,
    /// The one the user interacted with last
    active: Option<Output>,
    /// Globals on their way out, and since when
    retired: Vec<(Instant, GlobalId)>,
}

impl Screens {
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Screen> {
        self.list.iter()
    }

    pub(crate) fn states(&self) -> Vec<ScreenState> {
        self.list.iter().map(ScreenState::of).collect()
    }

    /// Sets screens up. The backend has to follow, and the layout too.
    pub(crate) fn set_states(&mut self, states: &[ScreenState]) {
        for state in states {
            let Some(screen) = self.find_mut(&state.name) else {
                continue;
            };
            let old = ScreenState::of(screen);
            screen.enabled = state.enabled;
            screen.position = state.position;
            // Clients only hear about what changes
            let mode = state.mode.filter(|mode| old.mode != Some(*mode));
            let transform = (old.transform != state.transform).then_some(state.transform);
            let scale = (old.scale != state.scale).then(|| output_scale(state.scale));
            if mode.is_some() || transform.is_some() || scale.is_some() {
                screen
                    .output
                    .change_current_state(mode, transform, scale, None);
            }
        }
    }

    pub(crate) fn find(&self, name: &str) -> Option<&Screen> {
        self.list.iter().find(|screen| screen.output.name() == name)
    }

    pub(crate) fn find_mut(&mut self, name: &str) -> Option<&mut Screen> {
        self.list
            .iter_mut()
            .find(|screen| screen.output.name() == name)
    }

    /// Turns one on when none is, such as after unplugging the only one that was.
    pub(crate) fn ensure_one_is_on(&mut self) {
        if !self.list.iter().any(|screen| screen.enabled)
            && let Some(first) = self.list.first_mut()
        {
            first.enabled = true;
        }
    }

    /// Adds a screen that was plugged in, before the one at `index`.
    pub(crate) fn insert(&mut self, index: usize, screen: Screen) {
        self.list.insert(index.min(self.list.len()), screen);
    }

    /// Puts the screens in the order of `names`, with the others last.
    pub(crate) fn sort_by_names(&mut self, names: &[&str]) {
        self.list.sort_by_key(|screen| {
            let name = screen.output.name();
            names
                .iter()
                .position(|other| *other == name)
                .unwrap_or(names.len())
        });
    }

    /// Forgets a screen that was unplugged.
    pub(crate) fn remove(&mut self, display: &DisplayHandle, name: &str) {
        let Some(index) = self
            .list
            .iter()
            .position(|screen| screen.output.name() == name)
        else {
            return;
        };
        let screen = self.list.remove(index);
        self.retire(display, screen.global);
    }

    /// Stops announcing a global now, and removes it later.
    fn retire(&mut self, display: &DisplayHandle, global: Option<GlobalId>) {
        if let Some(global) = global {
            display.disable_global::<Aurora>(global.clone());
            self.retired.push((Instant::now(), global));
        }
    }
}

/// Reads `1920x1080@60`, or `1920x1080` for 60 Hz.
pub(crate) fn parse_mode(text: &str) -> Result<Mode, String> {
    let parsed = || {
        let (size, refresh) = text.split_once('@').unwrap_or((text, "60"));
        let (width, height) = size.split_once('x')?;
        let width: i32 = width.trim().parse().ok()?;
        let height: i32 = height.trim().parse().ok()?;
        let refresh: f64 = refresh.trim().parse().ok()?;
        let sides = 1..=MAX_SIZE;
        (sides.contains(&width) && sides.contains(&height) && (1.0..=1000.0).contains(&refresh))
            .then(|| Mode {
                size: (width, height).into(),
                refresh: (refresh * 1000.0).round() as i32,
            })
    };
    parsed().ok_or_else(|| format!("\"{text}\" is not a mode, such as 1920x1080@60"))
}

/// Writes a mode as [`parse_mode`] reads it, to the millihertz.
pub(crate) fn format_mode(mode: Mode) -> String {
    let Size { w, h, .. } = mode.size;
    let refresh = format!("{:.3}", f64::from(mode.refresh) / 1000.0);
    let refresh = refresh.trim_end_matches('0').trim_end_matches('.');
    format!("{w}x{h}@{refresh}")
}

/// A transform in a file: `90` is a number, and `flipped-90` is not
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
pub(crate) enum Turn {
    Degrees(u32),
    Name(String),
}

impl From<Transform> for Turn {
    fn from(transform: Transform) -> Self {
        match transform {
            Transform::Normal => Turn::Name("normal".into()),
            Transform::_90 => Turn::Degrees(90),
            Transform::_180 => Turn::Degrees(180),
            Transform::_270 => Turn::Degrees(270),
            Transform::Flipped => Turn::Name("flipped".into()),
            Transform::Flipped90 => Turn::Name("flipped-90".into()),
            Transform::Flipped180 => Turn::Name("flipped-180".into()),
            Transform::Flipped270 => Turn::Name("flipped-270".into()),
        }
    }
}

pub(crate) fn parse_transform(turn: &Turn) -> Result<Transform, String> {
    let name = match turn {
        Turn::Degrees(degrees) => degrees.to_string(),
        Turn::Name(name) => name.clone(),
    };
    Ok(match name.as_str() {
        "normal" | "0" => Transform::Normal,
        "90" => Transform::_90,
        "180" => Transform::_180,
        "270" => Transform::_270,
        "flipped" => Transform::Flipped,
        "flipped-90" => Transform::Flipped90,
        "flipped-180" => Transform::Flipped180,
        "flipped-270" => Transform::Flipped270,
        _ => {
            return Err(format!(
                "\"{name}\" is not a transform: use normal, 90, 180 or 270, or flipped, \
                 flipped-90, flipped-180 or flipped-270"
            ));
        }
    })
}

/// The scale of an output, which clients only know rounded up.
pub(crate) fn output_scale(scale: f64) -> OutputScale {
    if scale.fract() == 0.0 {
        OutputScale::Integer(scale as i32)
    } else {
        OutputScale::Fractional(scale)
    }
}

/// The size of an output on the desktop.
fn logical_size(output: &Output) -> Size<i32, Logical> {
    let Some(mode) = output.current_mode() else {
        return Size::default();
    };
    // The same as Space::output_geometry, for outputs that are not mapped yet
    output
        .current_transform()
        .transform_size(mode.size)
        .to_f64()
        .to_logical(output.current_scale().fractional_scale())
        .to_i32_ceil()
}

/// Tells the surfaces of a tree the scale to draw at, before they draw or when
/// it changes. Clients do not all follow the scale of the output by themselves.
pub(crate) fn send_scale(surface: &WlSurface, scale: i32) {
    with_surfaces_surface_tree(surface, |surface, states| {
        send_surface_state(surface, states, scale, Transform::Normal);
    });
}

/// Where a screen was put, if it was, and its size
type Placement = (Option<Point<i32, Logical>>, Size<i32, Logical>);

/// Where screens go, from where they were put, if they were, and their size.
/// The others go from left to right, each next to the ones before it, and skip
/// the ones that were put in the way.
fn arrange(screens: &[Placement]) -> Vec<Point<i32, Logical>> {
    let fixed: Vec<_> = screens
        .iter()
        .filter_map(|(position, size)| Some(Rectangle::new((*position)?, *size)))
        .collect();
    let mut right = 0;
    let mut first = true;
    screens
        .iter()
        .map(|(position, size)| {
            let location = position.unwrap_or_else(|| {
                let mut place = Rectangle::new((right, 0).into(), *size);
                while let Some(taken) = fixed.iter().find(|taken| taken.overlaps(place)) {
                    place.loc.x = taken.loc.x + taken.size.w;
                }
                place.loc
            });
            let edge = location.x + size.w;
            right = if std::mem::take(&mut first) {
                edge
            } else {
                right.max(edge)
            };
            location
        })
        .collect()
}

/// How far apart two rectangles are, squared. Nothing when they touch.
fn distance(a: Rectangle<i32, Logical>, b: Rectangle<i32, Logical>) -> i64 {
    let gap = |start: i32, size: i32, other: i32, other_size: i32| {
        i64::from(
            (other - (start + size))
                .max(start - (other + other_size))
                .max(0),
        )
    };
    let x = gap(a.loc.x, a.size.w, b.loc.x, b.size.w);
    let y = gap(a.loc.y, a.size.h, b.loc.y, b.size.h);
    x * x + y * y
}

/// The screen that shows most of `rect`, or else the nearest one.
fn best_screen(
    screens: impl IntoIterator<Item = Rectangle<i32, Logical>>,
    rect: Rectangle<i32, Logical>,
) -> Option<usize> {
    let mut best: Option<(usize, (i64, i64))> = None;
    for (index, screen) in screens.into_iter().enumerate() {
        let shown = screen
            .intersection(rect)
            .map_or(0, |part| i64::from(part.size.w) * i64::from(part.size.h));
        let score = (shown, -distance(screen, rect));
        // The first one wins a tie
        if best.is_none_or(|(_, other)| score > other) {
            best = Some((index, score));
        }
    }
    best.map(|(index, _)| index)
}

/// Keep a location on the pixels of an area.
fn clamp_to(location: Point<f64, Logical>, area: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    let min = area.loc.to_f64();
    let max = (area.loc + area.size).to_f64() - Point::from((1.0, 1.0));
    (
        location.x.clamp(min.x, max.x.max(min.x)),
        location.y.clamp(min.y, max.y.max(min.y)),
    )
        .into()
}

/// The pixel at a location, which has a size so that it can overlap
fn pixel(location: Point<f64, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(location.to_i32_floor(), (1, 1).into())
}

impl Aurora {
    /// The outputs with their place on the desktop, the most important first.
    fn placed_outputs(&self) -> &[(Output, Rectangle<i32, Logical>)] {
        &self.screens.shown
    }

    pub(crate) fn output_geometry(&self, output: &Output) -> Option<Rectangle<i32, Logical>> {
        self.space.output_geometry(output)
    }

    /// The part of an output not reserved by panels.
    pub(crate) fn work_area(&self, output: &Output) -> Option<Rectangle<i32, Logical>> {
        let origin = self.output_geometry(output)?.loc;
        let mut zone = layer_map_for_output(output).non_exclusive_zone();
        zone.loc += origin;
        Some(zone)
    }

    pub(crate) fn output_at(&self, location: Point<f64, Logical>) -> Option<Output> {
        self.placed_outputs()
            .iter()
            .find(|(_, geometry)| geometry.to_f64().contains(location))
            .map(|(output, _)| output.clone())
    }

    /// The output that shows most of `rect`, or else the nearest one.
    pub(crate) fn output_for_rect(&self, rect: Rectangle<i32, Logical>) -> Option<Output> {
        let outputs = self.placed_outputs();
        let index = best_screen(outputs.iter().map(|(_, geometry)| *geometry), rect)?;
        Some(outputs[index].0.clone())
    }

    /// The output the user interacted with last, or else the first one.
    pub(crate) fn active_output(&self) -> Option<Output> {
        self.screens
            .active
            .as_ref()
            .or_else(|| self.placed_outputs().first().map(|(output, _)| output))
            .cloned()
    }

    /// The user did something on an output.
    pub(crate) fn set_active_output(&mut self, output: Option<Output>) {
        if output.is_none() || self.screens.active == output {
            return;
        }
        self.screens.active = output;
        self.send_active_output();
    }

    /// The user chose a window without pointing at it.
    pub(crate) fn set_active_output_of(&mut self, window: &Window) {
        let output = self.output_for_window(window);
        self.set_active_output(output);
    }

    /// The scale at which a window is sharp on every output it is on.
    pub(crate) fn window_scale(&self, window: &Window) -> i32 {
        let on = self.space.outputs_for_element(window);
        let scale = |output: &Output| output.current_scale().integer_scale();
        on.iter()
            .map(scale)
            .max()
            .or_else(|| self.output_for_window(window).as_ref().map(scale))
            .unwrap_or(1)
    }

    /// Tells every surface that can be seen the scale to draw at.
    pub(crate) fn send_scales(&self) {
        for window in self.space.elements() {
            let scale = self.window_scale(window);
            window.with_surfaces(|surface, states| {
                send_surface_state(surface, states, scale, Transform::Normal);
            });
        }
        for output in self.space.outputs() {
            let scale = output.current_scale().integer_scale();
            for layer in layer_map_for_output(output).layers() {
                layer.with_surfaces(|surface, states| {
                    send_surface_state(surface, states, scale, Transform::Normal);
                });
            }
            if let Some(surface) = self.lock_surface(output) {
                send_scale(&surface, scale);
            }
        }
        let pointer = self.seat.get_pointer().unwrap().current_location();
        if let Some(output) = self.output_at(pointer) {
            for (surface, _) in self.pointer_surfaces() {
                send_scale(&surface, output.current_scale().integer_scale());
            }
        }
    }

    /// Where a window is, with its frame, even while it is minimized.
    fn window_rect(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let location = if window.state().minimized {
            window.state().hidden_at
        } else {
            self.space.element_location(window)?
        };
        Some(Rectangle::new(
            location,
            window.insets().outer(window.content()).size,
        ))
    }

    /// The output a window belongs to: the one that shows most of it. One that
    /// is not shown yet goes where it asked to, to its parent, or to the user.
    pub(crate) fn output_for_window(&self, window: &Window) -> Option<Output> {
        let Some(rect) = self.window_rect(window) else {
            let wanted = window.state().wanted_output.clone();
            return wanted
                .and_then(|output| output.upgrade())
                .filter(|output| self.output_geometry(output).is_some())
                .or_else(|| self.output_for_window(&self.parent_of(window)?))
                .or_else(|| self.active_output());
        };
        // One that fills a part of an output starts on it, and may not have the
        // size for it yet
        if window.is_fullscreen() || window.state().layout != Layout::Floating {
            let output = self.output_at(rect.loc.to_f64());
            if output.is_some() {
                return output;
            }
        }
        self.output_for_rect(rect)
    }

    /// Where the pointer ends up when a mouse moves it from `from` to `to`: it
    /// goes from one screen to the next, and stops at the edges of the desktop.
    pub(crate) fn constrain_pointer(
        &self,
        from: Point<f64, Logical>,
        to: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        if self.output_at(to).is_some() {
            return to;
        }
        self.output_at(from)
            .or_else(|| self.output_for_rect(pixel(from)))
            .and_then(|output| self.output_geometry(&output))
            .map_or(from, |geometry| clamp_to(to, geometry))
    }

    /// The nearest location that is on a screen.
    pub(crate) fn nearest_on_screen(&self, to: Point<f64, Logical>) -> Point<f64, Logical> {
        if self.output_at(to).is_some() {
            return to;
        }
        self.output_for_rect(pixel(to))
            .and_then(|output| self.output_geometry(&output))
            .map_or(to, |geometry| clamp_to(to, geometry))
    }

    /// Sets the screens up as they were the last time that the same ones were
    /// plugged in, after some came or went: `plugged_in` are the new ones.
    /// The layout has to follow.
    pub(crate) fn recall_setup(&mut self, plugged_in: &[String]) {
        let states = self.setups.recall(&self.screens, plugged_in);
        self.screens.set_states(&states);
    }

    /// Makes the desktop follow the screens, after some were added, removed
    /// or changed: windows and the pointer move along with their screen, or to
    /// the nearest one when theirs is gone.
    pub(crate) fn layout_screens(&mut self) {
        let before = std::mem::take(&mut self.screens.shown);
        let windows: Vec<_> = self
            .windows
            .iter()
            .filter_map(|window| {
                let rect = self.window_rect(window)?;
                // The start, for a window that fills a part of its output
                let filling = window.is_fullscreen() || window.state().layout != Layout::Floating;
                let home = filling
                    .then(|| before.iter().position(|(_, old)| old.contains(rect.loc)))
                    .flatten()
                    .or_else(|| best_screen(before.iter().map(|(_, old)| *old), rect))?;
                Some((window.clone(), rect.loc, home))
            })
            .collect();

        self.place_outputs(&before);

        // How far what was on each screen moves
        let after = self.screens.shown.clone();
        let moves: Vec<_> = before
            .iter()
            .map(|(output, old)| {
                let new = after
                    .iter()
                    .find(|(other, _)| other == output)
                    .or_else(|| after.get(best_screen(after.iter().map(|(_, new)| *new), *old)?))
                    .map_or(old.loc, |(_, new)| new.loc);
                new - old.loc
            })
            .collect();
        for (window, location, home) in windows {
            let by = moves[home];
            if by == Point::default() {
                continue;
            }
            window.update_state(|state| {
                if let Some(restore) = &mut state.restore {
                    restore.location += by;
                }
            });
            self.move_window(&window, location + by);
        }

        for (output, _) in &after {
            layer_map_for_output(output).arrange();
        }
        self.rearrange_windows();
        self.keep_pointer_on_screen(&before, &moves);
        if self
            .screens
            .active
            .as_ref()
            .is_none_or(|active| !after.iter().any(|(output, _)| output == active))
        {
            self.screens.active = None;
            let pointer = self.seat.get_pointer().unwrap().current_location();
            let active = self.output_at(pointer).or_else(|| self.active_output());
            self.set_active_output(active);
        }
        self.refresh_lock_outputs();
        self.refresh_layer_focus();
    }

    /// Maps the screens that are on where they go, and unmaps the others.
    fn place_outputs(&mut self, before: &[(Output, Rectangle<i32, Logical>)]) {
        let enabled: Vec<_> = self
            .screens
            .iter()
            .filter(|screen| screen.enabled && screen.output.current_mode().is_some())
            .map(|screen| {
                let size = logical_size(&screen.output);
                (screen.output.clone(), (screen.position, size))
            })
            .collect();
        for (output, _) in before {
            if !enabled.iter().any(|(other, _)| other == output) {
                self.unmap_output(output);
            }
        }
        let places = arrange(&enabled.iter().map(|(_, place)| *place).collect::<Vec<_>>());
        for ((output, (_, size)), location) in enabled.into_iter().zip(places) {
            let mapped = self.space.output_geometry(&output).is_some();
            if !mapped || output.current_location() != location {
                output.change_current_state(None, None, None, Some(location));
            }
            self.space.map_output(&output, location);
            self.screens
                .shown
                .push((output, Rectangle::new(location, size)));
        }
        for screen in &mut self.screens.list {
            let shown = self
                .screens
                .shown
                .iter()
                .any(|(output, _)| *output == screen.output);
            // Clients learn about it once it has its place
            if shown && screen.global.is_none() {
                screen.global = Some(screen.output.create_global::<Aurora>(&self.display));
            }
        }
        let off: Vec<_> = self
            .screens
            .list
            .iter_mut()
            .filter(|screen| !screen.enabled)
            .map(|screen| screen.global.take())
            .collect();
        for global in off {
            self.screens.retire(&self.display, global);
        }
    }

    fn unmap_output(&mut self, output: &Output) {
        self.space.unmap_output(output);
        let mut map = layer_map_for_output(output);
        for layer in map.layers().cloned().collect::<Vec<_>>() {
            layer.layer_surface().send_close();
            map.unmap_layer(&layer);
        }
    }

    /// `moves` says how far the content of each output in `before` moved.
    fn keep_pointer_on_screen(
        &mut self,
        before: &[(Output, Rectangle<i32, Logical>)],
        moves: &[Point<i32, Logical>],
    ) {
        let Some((_, first)) = self.placed_outputs().first() else {
            return;
        };
        let current = self.seat.get_pointer().unwrap().current_location();
        let location = if before.is_empty() {
            // Start in the middle of the screen
            (first.loc + first.size.downscale(2).to_point()).to_f64()
        } else {
            let by = before
                .iter()
                .position(|(_, old)| old.to_f64().contains(current))
                .map_or(Point::default(), |index| moves[index]);
            self.nearest_on_screen(current + by.to_f64())
        };
        if location != current {
            self.move_pointer(location, 0);
        }
    }

    /// Removes the globals of the screens that went away long enough ago. The
    /// next event is soon enough.
    pub(crate) fn remove_retired_globals(&mut self, now: Instant) {
        let display = &self.display;
        self.screens.retired.retain(|(since, global)| {
            let waiting = now.duration_since(*since) < GLOBAL_REMOVAL_DELAY;
            if !waiting {
                display.remove_global::<Aurora>(global.clone());
            }
            waiting
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    type Numbers = (Option<(i32, i32)>, (i32, i32));

    fn places(screens: &[Numbers]) -> Vec<(i32, i32)> {
        let screens: Vec<_> = screens
            .iter()
            .map(|(position, size)| (position.map(Point::from), Size::from(*size)))
            .collect();
        arrange(&screens)
            .into_iter()
            .map(|location| (location.x, location.y))
            .collect()
    }

    #[test]
    fn screens_go_from_left_to_right() {
        assert_eq!(places(&[]), []);
        assert_eq!(
            places(&[
                (None, (1920, 1080)),
                (None, (1280, 1024)),
                (None, (800, 600))
            ]),
            [(0, 0), (1920, 0), (3200, 0)]
        );
    }

    #[test]
    fn a_screen_stays_where_it_was_put_and_the_others_make_room() {
        // Next to the one before it, which is where the second was put too
        assert_eq!(
            places(&[(None, (1280, 800)), (Some((1280, 0)), (1080, 1920))]),
            [(0, 0), (1280, 0)]
        );
        // Below, and the next one goes on at the right
        assert_eq!(
            places(&[
                (None, (1280, 800)),
                (Some((0, 800)), (1920, 1080)),
                (None, (640, 480))
            ]),
            [(0, 0), (0, 800), (1920, 0)]
        );
        // In the way
        assert_eq!(
            places(&[(None, (1280, 800)), (Some((100, 0)), (1920, 1080))]),
            [(2020, 0), (100, 0)]
        );
        // On the left of where the others start
        assert_eq!(
            places(&[(Some((-1920, 0)), (1920, 1080)), (None, (1280, 800))]),
            [(-1920, 0), (0, 0)]
        );
    }

    #[test]
    fn a_window_belongs_to_the_screen_that_shows_most_of_it() {
        let screens = [rect(0, 0, 1000, 800), rect(1000, 0, 1000, 800)];
        let best = |window| best_screen(screens, window);
        assert_eq!(best(rect(900, 100, 400, 300)), Some(1));
        assert_eq!(best(rect(700, 100, 400, 300)), Some(0));
        // Half and half
        assert_eq!(best(rect(800, 100, 400, 300)), Some(0));
        // On none of them
        assert_eq!(best(rect(2500, 100, 400, 300)), Some(1));
        assert_eq!(best(rect(-900, 100, 400, 300)), Some(0));
        assert_eq!(best_screen([], rect(0, 0, 10, 10)), None);
    }

    #[test]
    fn locations_stay_on_the_pixels_of_the_area() {
        let area = rect(100, 50, 1280, 720);
        let clamp = |x, y| {
            let point = clamp_to((x, y).into(), area);
            (point.x, point.y)
        };
        assert_eq!(clamp(500.5, 300.25), (500.5, 300.25));
        assert_eq!(clamp(-20.0, 2000.0), (100.0, 769.0));
        assert_eq!(clamp(1500.0, 10.0), (1379.0, 50.0));
    }
}
