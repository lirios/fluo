// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A setup of the screens that is being edited.

use crate::{
    Mode, Screen, Setup, Transform,
    layout::{self, Rect, Side},
};

/// The shorter side of a screen cannot have fewer logical pixels than this, or
/// windows do not fit
const SHORTEST: f64 = 360.0;

/// The scales to choose from, in percent
const SCALES: std::ops::RangeInclusive<i32> = 100..=300;
const SCALE_STEP: usize = 25;

/// The screens as they are, and as they are wanted
#[derive(Clone, Debug, Default)]
pub struct Draft {
    current: Vec<Screen>,
    screens: Vec<Screen>,
}

impl Draft {
    /// Takes the screens as they are now. When they are not as they were, what
    /// was edited is dropped, as it was meant for something else.
    pub fn update(&mut self, screens: Vec<Screen>) {
        if self.current != screens {
            self.current = screens;
            self.reset();
        }
    }

    /// Forgets the changes
    pub fn reset(&mut self) {
        self.screens = self.current.clone();
    }

    /// The screens with the changes
    pub fn screens(&self) -> &[Screen] {
        &self.screens
    }

    pub fn is_changed(&self) -> bool {
        self.screens.iter().zip(&self.current).any(|(new, old)| {
            match (new.setup.enabled, old.setup.enabled) {
                // Nothing else matters while it is off
                (false, false) => false,
                _ => new.setup != old.setup,
            }
        })
    }

    /// The part of the desktop that the screens that are on take
    pub fn desktop(&self) -> Rect {
        let rects = self.shown().map(|index| {
            let screen = &self.screens[index];
            Rect::new(screen.setup.position.unwrap_or_default(), screen.size())
        });
        rects
            .reduce(|all, rect| all.united(&rect))
            .unwrap_or(Rect::new((0, 0), (0, 0)))
    }

    /// What to ask of the compositor, by the name of the screen
    pub fn setups(&self) -> Vec<(String, Setup)> {
        self.screens
            .iter()
            .map(|screen| (screen.name.clone(), screen.setup.clone()))
            .collect()
    }

    /// Whether it is the only one that is on, which cannot be turned off
    pub fn is_last_on(&self, name: &str) -> bool {
        let mut on = self.screens.iter().filter(|screen| screen.setup.enabled);
        on.next().is_some_and(|screen| screen.name == name) && on.next().is_none()
    }

    pub fn set_enabled(&mut self, name: &str, enabled: bool) {
        let Some(index) = self.find(name) else {
            return;
        };
        if self.screens[index].setup.enabled == enabled || (!enabled && self.is_last_on(name)) {
            return;
        }
        if !enabled {
            self.screens[index].setup.enabled = false;
            self.arrange(None, |_, _| {});
            return;
        }
        // On the right of the others, unless it is known where it was
        let right = self
            .screens
            .iter()
            .filter(|screen| screen.setup.enabled)
            .filter_map(|screen| Some(screen.setup.position?.0 + screen.size().0))
            .max()
            .unwrap_or_default();
        let screen = &mut self.screens[index];
        let Some(mode) = screen.setup.mode.or(screen.default_mode()) else {
            return;
        };
        screen.setup.mode = Some(mode);
        screen.setup.enabled = true;
        screen.setup.position.get_or_insert((right, 0));
        self.arrange(Some(index), |_, _| {});
    }

    /// Changes the resolution, keeping the refresh rate if it has it
    pub fn set_resolution(&mut self, name: &str, size: (i32, i32)) {
        let Some(index) = self.find(name) else {
            return;
        };
        let screen = &self.screens[index];
        let rates = screen.refresh_rates(size);
        let same = screen
            .setup
            .mode
            .map(|mode| mode.refresh)
            .filter(|refresh| rates.contains(refresh));
        let preferred = screen
            .preferred
            .filter(|mode| mode.size() == size)
            .map(|mode| mode.refresh);
        let Some(refresh) = same.or(preferred).or(rates.first().copied()) else {
            return;
        };
        self.change(index, |setup| {
            setup.mode = Some(Mode {
                width: size.0,
                height: size.1,
                refresh,
            });
        });
    }

    /// Changes the refresh rate, in millihertz
    pub fn set_refresh_rate(&mut self, name: &str, refresh: i32) {
        let Some(index) = self.find(name) else {
            return;
        };
        let screen = &self.screens[index];
        let Some(mode) = screen.setup.mode else {
            return;
        };
        if screen.refresh_rates(mode.size()).contains(&refresh) {
            self.change(index, |setup| setup.mode = Some(Mode { refresh, ..mode }));
        }
    }

    pub fn set_scale(&mut self, name: &str, scale: f64) {
        if let Some(index) = self.find(name)
            && scale > 0.0
        {
            self.change(index, |setup| setup.scale = scale);
        }
    }

    pub fn set_transform(&mut self, name: &str, transform: Transform) {
        if let Some(index) = self.find(name) {
            self.change(index, |setup| setup.transform = transform);
        }
    }

    /// Puts a screen as close to a position as the others allow
    pub fn move_to(&mut self, name: &str, position: (i32, i32)) {
        if let Some(index) = self.find(name) {
            self.arrange(Some(index), |rects, at| {
                if let Some(at) = at {
                    (rects[at].x, rects[at].y) = position;
                }
            });
        }
    }

    /// Puts a screen on a side of the others
    pub fn place_beside(&mut self, name: &str, side: Side) {
        if let Some(index) = self.find(name) {
            self.arrange(Some(index), |rects, at| {
                let Some(at) = at else {
                    return;
                };
                let mut others = rects.clone();
                let moving = others.remove(at);
                (rects[at].x, rects[at].y) = layout::place_beside(moving, &others, side);
            });
        }
    }

    fn find(&self, name: &str) -> Option<usize> {
        self.screens.iter().position(|screen| screen.name == name)
    }

    /// Changes what the size depends on, and has the others follow
    fn change(&mut self, index: usize, change: impl FnOnce(&mut Setup)) {
        let mut setup = self.screens[index].setup.clone();
        change(&mut setup);
        let old = self.screens[index].size();
        let changed = Screen {
            setup: setup.clone(),
            ..Screen::default()
        };
        let new = changed.size();
        if old != new && setup.enabled {
            // By the old size, which the others are next to
            let at = self.shown().position(|shown| shown == index);
            self.arrange(None, |rects, _| {
                if let Some(at) = at {
                    layout::resize(rects, at, new);
                }
            });
            setup.position = self.screens[index].setup.position;
        }
        self.screens[index].setup = setup;
    }

    /// The indices of the screens that are on
    fn shown(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.screens.len()).filter(|index| self.screens[*index].setup.enabled)
    }

    /// Changes the places of the screens that are on, and makes them fit.
    /// `change` gets them, and which one is that at `moved`.
    fn arrange(
        &mut self,
        moved: Option<usize>,
        change: impl FnOnce(&mut Vec<Rect>, Option<usize>),
    ) {
        let shown: Vec<_> = self.shown().collect();
        let mut rects: Vec<_> = shown
            .iter()
            .map(|index| {
                let screen = &self.screens[*index];
                Rect::new(screen.setup.position.unwrap_or_default(), screen.size())
            })
            .collect();
        let moved = moved.and_then(|moved| shown.iter().position(|index| *index == moved));
        change(&mut rects, moved);
        layout::settle(&mut rects, moved);
        for (index, rect) in shown.into_iter().zip(rects) {
            self.screens[index].setup.position = Some(rect.position());
        }
    }
}

impl Screen {
    /// The mode for a screen that has none yet
    fn default_mode(&self) -> Option<Mode> {
        self.preferred.or_else(|| {
            let largest =
                |mode: &&Mode| (i64::from(mode.width) * i64::from(mode.height), mode.refresh);
            self.modes.iter().max_by_key(largest).copied()
        })
    }

    /// The modes, with the current one if it is not among them
    fn all_modes(&self) -> impl Iterator<Item = Mode> + '_ {
        self.modes.iter().copied().chain(self.setup.mode)
    }

    /// The resolutions to choose from, the largest first
    pub fn resolutions(&self) -> Vec<(i32, i32)> {
        let mut sizes: Vec<_> = self.all_modes().map(|mode| mode.size()).collect();
        sizes.sort_by_key(|(width, height)| {
            std::cmp::Reverse((i64::from(*width) * i64::from(*height), *width))
        });
        sizes.dedup();
        sizes
    }

    /// The refresh rates of a resolution in millihertz, the highest first
    pub fn refresh_rates(&self, size: (i32, i32)) -> Vec<i32> {
        let mut rates: Vec<_> = self
            .all_modes()
            .filter(|mode| mode.size() == size)
            .map(|mode| mode.refresh)
            .collect();
        rates.sort_by_key(|rate| std::cmp::Reverse(*rate));
        rates.dedup();
        rates
    }

    /// The scales to choose from, the smallest first
    pub fn scales(&self) -> Vec<f64> {
        let shorter = self
            .setup
            .mode
            .map_or(0.0, |mode| f64::from(mode.width.min(mode.height)));
        let mut scales: Vec<_> = SCALES
            .step_by(SCALE_STEP)
            .map(|percent| f64::from(percent) / 100.0)
            .filter(|scale| *scale == 1.0 || shorter / scale >= SHORTEST)
            .collect();
        if !scales.contains(&self.setup.scale) {
            scales.push(self.setup.scale);
            scales.sort_by(f64::total_cmp);
        }
        scales
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: i32, height: i32, refresh: i32) -> Mode {
        Mode {
            width,
            height,
            refresh,
        }
    }

    fn screen(name: &str, modes: &[Mode], x: i32) -> Screen {
        Screen {
            name: name.into(),
            modes: modes.to_vec(),
            preferred: modes.first().copied(),
            setup: Setup {
                enabled: true,
                mode: modes.first().copied(),
                position: Some((x, 0)),
                ..Setup::default()
            },
            ..Screen::default()
        }
    }

    fn screens() -> Vec<Screen> {
        let laptop = [mode(1920, 1200, 60_000), mode(1280, 800, 60_000)];
        let desk = [
            mode(2560, 1440, 59_951),
            mode(1920, 1080, 60_000),
            mode(2560, 1440, 144_000),
            mode(1920, 1080, 120_000),
        ];
        vec![screen("eDP-1", &laptop, 0), screen("DP-1", &desk, 1920)]
    }

    fn draft() -> Draft {
        let mut draft = Draft::default();
        draft.update(screens());
        draft
    }

    fn position(draft: &Draft, name: &str) -> (i32, i32) {
        draft.screens[draft.find(name).unwrap()]
            .setup
            .position
            .unwrap()
    }

    #[test]
    fn a_change_can_be_taken_back() {
        let mut draft = draft();
        assert!(!draft.is_changed());
        draft.set_scale("eDP-1", 1.5);
        assert!(draft.is_changed());
        assert_eq!(position(&draft, "DP-1"), (1280, 0));
        draft.set_scale("eDP-1", 1.0);
        assert!(!draft.is_changed());
        draft.move_to("DP-1", (-3000, 0));
        assert_eq!(position(&draft, "DP-1"), (0, 0));
        assert_eq!(position(&draft, "eDP-1"), (2560, 0));
        assert_eq!(draft.desktop(), Rect::new((0, 0), (4480, 1440)));
        draft.reset();
        assert!(!draft.is_changed());
        assert_eq!(draft.screens(), screens());
    }

    #[test]
    fn a_screen_dropped_where_it_was_changes_nothing() {
        let mut draft = draft();
        draft.move_to("DP-1", (1950, 20));
        assert!(!draft.is_changed());
        draft.place_beside("DP-1", Side::Right);
        assert!(!draft.is_changed());
        draft.place_beside("DP-1", Side::Left);
        assert_eq!(position(&draft, "eDP-1"), (2560, 0));
    }

    #[test]
    fn turning_a_screen_moves_the_next_one() {
        let mut draft = draft();
        draft.set_transform("eDP-1", Transform::Turned90);
        assert_eq!(draft.screens()[0].size(), (1200, 1920));
        assert_eq!(position(&draft, "DP-1"), (1200, 0));
    }

    #[test]
    fn one_screen_stays_on() {
        let mut draft = draft();
        assert!(!draft.is_last_on("eDP-1"));
        draft.set_enabled("eDP-1", false);
        assert_eq!(position(&draft, "DP-1"), (0, 0));
        assert!(draft.is_last_on("DP-1") && !draft.is_last_on("eDP-1"));
        draft.set_enabled("DP-1", false);
        assert!(draft.screens()[1].setup.enabled);
        // It comes back where it was
        draft.set_enabled("eDP-1", true);
        assert!(draft.screens()[0].setup.enabled);
        assert!(!draft.is_last_on("DP-1"));
    }

    #[test]
    fn a_screen_that_was_off_gets_a_mode_and_a_place() {
        let mut screens = screens();
        screens[1].setup = Setup::default();
        let mut draft = Draft::default();
        draft.update(screens);
        // Nothing that matters while it is off
        draft.set_scale("DP-1", 2.0);
        assert!(!draft.is_changed());
        draft.set_scale("DP-1", 1.0);
        draft.set_enabled("DP-1", true);
        assert!(draft.is_changed());
        assert_eq!(
            draft.screens()[1].setup.mode,
            Some(mode(2560, 1440, 59_951))
        );
        assert_eq!(position(&draft, "DP-1"), (1920, 0));
    }

    #[test]
    fn modes_are_chosen_by_resolution_and_refresh_rate() {
        let mut draft = draft();
        let desk = &draft.screens()[1];
        assert_eq!(desk.resolutions(), [(2560, 1440), (1920, 1080)]);
        assert_eq!(desk.refresh_rates((2560, 1440)), [144_000, 59_951]);
        let current = |draft: &Draft| draft.screens()[1].setup.mode.unwrap();
        // The highest, as it lacks the one from before
        draft.set_resolution("DP-1", (1920, 1080));
        assert_eq!(current(&draft), mode(1920, 1080, 120_000));
        draft.set_refresh_rate("DP-1", 60_000);
        assert_eq!(current(&draft), mode(1920, 1080, 60_000));
        // The preferred one
        draft.set_resolution("DP-1", (2560, 1440));
        assert_eq!(current(&draft), mode(2560, 1440, 59_951));
        // Not there
        draft.set_resolution("DP-1", (640, 480));
        draft.set_refresh_rate("DP-1", 75_000);
        assert_eq!(current(&draft), mode(2560, 1440, 59_951));
    }

    #[test]
    fn scales_leave_room_for_windows() {
        let mut small = screen("eDP-1", &[mode(1280, 720, 60_000)], 0);
        assert_eq!(small.scales(), [1.0, 1.25, 1.5, 1.75, 2.0]);
        small.setup.scale = 1.1;
        assert_eq!(small.scales(), [1.0, 1.1, 1.25, 1.5, 1.75, 2.0]);
        let tiny = screen("DSI-1", &[mode(320, 240, 60_000)], 0);
        assert_eq!(tiny.scales(), [1.0]);
        let large = screen("DP-1", &[mode(3840, 2160, 60_000)], 0);
        assert_eq!(large.scales().last(), Some(&3.0));
    }

    #[test]
    fn a_change_from_outside_drops_the_draft() {
        let mut draft = draft();
        draft.set_scale("eDP-1", 2.0);
        // Nothing new
        draft.update(screens());
        assert!(draft.is_changed());
        draft.update(screens().split_off(1));
        assert!(!draft.is_changed());
        assert_eq!(draft.screens().len(), 1);
    }

    #[test]
    fn unknown_screens_are_ignored() {
        let mut draft = draft();
        draft.set_enabled("HDMI-A-1", false);
        draft.set_scale("HDMI-A-1", 2.0);
        draft.move_to("HDMI-A-1", (5, 5));
        assert!(!draft.is_changed());
    }
}
