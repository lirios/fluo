// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where screens go on the desktop, in logical pixels.
//!
//! Screens may not overlap, and every one shares a part of an edge with
//! another: the pointer cannot cross a gap, nor a corner.

use crate::Transform;

/// The part of the shorter of two edges that they share at least when one
/// screen is put next to another, and the part of it within which they line up
const SHARED: i32 = 4;
const ALIGNED: i32 = 8;

/// The place of a screen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A side of a screen
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Above,
    Below,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Above, Side::Below];
}

impl Rect {
    pub fn new((x, y): (i32, i32), (width, height): (i32, i32)) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn position(&self) -> (i32, i32) {
        (self.x, self.y)
    }

    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }

    fn right(&self) -> i32 {
        self.x + self.width
    }

    fn bottom(&self) -> i32 {
        self.y + self.height
    }

    /// How much of the horizontal and of the vertical they have in common.
    /// Below zero, it is the gap between them.
    fn common(&self, other: &Rect) -> (i32, i32) {
        (
            self.right().min(other.right()) - self.x.max(other.x),
            self.bottom().min(other.bottom()) - self.y.max(other.y),
        )
    }

    /// The smallest one that has both
    pub fn united(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::new((x, y), (right - x, bottom - y))
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        let (x, y) = self.common(other);
        x > 0 && y > 0
    }

    /// Whether they share a part of an edge, more than a corner
    pub fn touches(&self, other: &Rect) -> bool {
        let (x, y) = self.common(other);
        (x == 0 && y > 0) || (x > 0 && y == 0)
    }
}

/// The size on the desktop of a screen with a mode of this size. The compositor
/// rounds it up as well, and screens next to each other have to fit exactly.
pub fn logical_size((width, height): (i32, i32), transform: Transform, scale: f64) -> (i32, i32) {
    let (width, height) = if transform.is_sideways() {
        (height, width)
    } else {
        (width, height)
    };
    let scaled = |length: i32| (f64::from(length) / scale).ceil() as i32;
    (scaled(width), scaled(height))
}

fn distance(a: (i32, i32), b: (i32, i32)) -> i64 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    x * x + y * y
}

/// The places along an edge, for something `length` long next to something at
/// `start` that is `other` long: the wanted one, lined up if it nearly is.
fn slide(wanted: i32, length: i32, start: i32, other: i32) -> i32 {
    let shorter = length.min(other);
    let shared = (shorter / SHARED).max(1);
    let place = wanted.clamp(start - length + shared, start + other - shared);
    // The starts, the ends and the middles
    [start, start + other - length, start + (other - length) / 2]
        .into_iter()
        .filter(|aligned| (aligned - place).abs() <= shorter / ALIGNED)
        .min_by_key(|aligned| (aligned - place).abs())
        .unwrap_or(place)
}

/// Where a screen of this size goes on a side of `other`, close to `wanted`
fn beside((width, height): (i32, i32), other: &Rect, side: Side, (x, y): (i32, i32)) -> (i32, i32) {
    match side {
        Side::Left => (other.x - width, slide(y, height, other.y, other.height)),
        Side::Right => (other.right(), slide(y, height, other.y, other.height)),
        Side::Above => (slide(x, width, other.x, other.width), other.y - height),
        Side::Below => (slide(x, width, other.x, other.width), other.bottom()),
    }
}

/// The places next to `others` that a screen of this size can go to
fn free_places<'a>(
    size: (i32, i32),
    others: &'a [Rect],
    sides: &'a [Side],
    wanted: (i32, i32),
) -> impl Iterator<Item = (i32, i32)> + 'a {
    // Where another one is in the way, right before and after it
    let mut near = vec![wanted];
    for other in others {
        near.extend([
            (other.x - size.0, other.y - size.1),
            (other.right(), other.bottom()),
            (wanted.0, other.y - size.1),
            (wanted.0, other.bottom()),
            (other.x - size.0, wanted.1),
            (other.right(), wanted.1),
        ]);
    }
    others
        .iter()
        .flat_map(move |other| sides.iter().map(move |side| (other, *side)))
        .flat_map(move |(other, side)| {
            near.clone()
                .into_iter()
                .map(move |place| beside(size, other, side, place))
        })
        .filter(move |place| {
            let place = Rect::new(*place, size);
            !others.iter().any(|other| other.overlaps(&place))
        })
}

/// The place nearest to `wanted` that is next to one of `others`, and on none
/// of them. A screen by itself goes to the start.
pub fn snap(size: (i32, i32), others: &[Rect], wanted: (i32, i32)) -> (i32, i32) {
    free_places(size, others, &Side::ALL, wanted)
        .min_by_key(|place| distance(*place, wanted))
        .unwrap_or_default()
}

/// The place on a side of the others for a screen that is moved there without a
/// pointer: next to the nearest one that has room on that side.
pub fn place_beside(moving: Rect, others: &[Rect], side: Side) -> (i32, i32) {
    let ahead = |(x, y): (i32, i32)| match side {
        Side::Left => x < moving.x,
        Side::Right => x > moving.x,
        Side::Above => y < moving.y,
        Side::Below => y > moving.y,
    };
    free_places(moving.size(), others, &[side], moving.position())
        .filter(|place| ahead(*place))
        .min_by_key(|place| distance(*place, moving.position()))
        .unwrap_or(moving.position())
}

/// Gives a screen another size, and moves what is on the right of it or below
/// it along with its edges. [`settle`] has to follow.
pub fn resize(screens: &mut [Rect], index: usize, (width, height): (i32, i32)) {
    let old = screens[index];
    for (other, rect) in screens.iter_mut().enumerate() {
        if other == index {
            (rect.width, rect.height) = (width, height);
        } else if rect.x >= old.right() {
            rect.x += width - old.width;
        } else if rect.y >= old.bottom() {
            rect.y += height - old.height;
        }
    }
}

/// Closes gaps and separates what overlaps, moving as little as it can, and
/// starts the desktop at 0,0. The screen that was `moved` goes where there is
/// room for it, and the others do not make any.
pub fn settle(screens: &mut [Rect], moved: Option<usize>) {
    let mut waiting: Vec<usize> = (0..screens.len())
        .filter(|index| Some(*index) != moved)
        .collect();
    let mut placed: Vec<Rect> = Vec::new();
    if !waiting.is_empty() {
        placed.push(screens[waiting.remove(0)]);
    }
    while !waiting.is_empty() {
        let fits = |index: &usize| {
            let rect = &screens[*index];
            placed.iter().any(|other| other.touches(rect))
                && !placed.iter().any(|other| other.overlaps(rect))
        };
        // The ones that are fine stay, before anything is put in their way
        let next = waiting.iter().position(fits).unwrap_or_else(|| {
            let moves = |index: &usize| {
                let rect = &screens[*index];
                distance(snap(rect.size(), &placed, rect.position()), rect.position())
            };
            (0..waiting.len())
                .min_by_key(|at| moves(&waiting[*at]))
                .unwrap_or_default()
        });
        let rect = &mut screens[waiting.remove(next)];
        if !placed.iter().any(|other| other.touches(rect))
            || placed.iter().any(|other| other.overlaps(rect))
        {
            (rect.x, rect.y) = snap(rect.size(), &placed, rect.position());
        }
        placed.push(*rect);
    }
    if let Some(moved) = moved {
        let rect = &mut screens[moved];
        (rect.x, rect.y) = snap(rect.size(), &placed, rect.position());
    }

    let left = screens.iter().map(|rect| rect.x).min().unwrap_or_default();
    let top = screens.iter().map(|rect| rect.y).min().unwrap_or_default();
    for rect in screens {
        rect.x -= left;
        rect.y -= top;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: (i32, i32) = (1280, 800);
    const DESK: (i32, i32) = (2560, 1440);

    fn at(position: (i32, i32), size: (i32, i32)) -> Rect {
        Rect::new(position, size)
    }

    fn positions(screens: &[Rect]) -> Vec<(i32, i32)> {
        screens.iter().map(Rect::position).collect()
    }

    /// What must hold of every layout
    #[track_caller]
    fn check(screens: &[Rect]) {
        for (index, screen) in screens.iter().enumerate() {
            let others = || {
                screens
                    .iter()
                    .enumerate()
                    .filter(|(other, _)| *other != index)
            };
            assert!(
                !others().any(|(_, other)| other.overlaps(screen)),
                "{screens:?}"
            );
            assert!(
                screens.len() == 1 || others().any(|(_, other)| other.touches(screen)),
                "{screens:?}"
            );
        }
        // All of them can be reached from the first
        let mut reached = vec![0];
        let mut next = 0;
        while next < reached.len() {
            for index in 0..screens.len() {
                if !reached.contains(&index) && screens[index].touches(&screens[reached[next]]) {
                    reached.push(index);
                }
            }
            next += 1;
        }
        assert_eq!(reached.len(), screens.len(), "{screens:?}");
        assert_eq!(screens.iter().map(|screen| screen.x).min(), Some(0));
        assert_eq!(screens.iter().map(|screen| screen.y).min(), Some(0));
    }

    #[test]
    fn sizes_are_turned_and_rounded_up() {
        assert_eq!(
            logical_size((1920, 1200), Transform::Normal, 1.5),
            (1280, 800)
        );
        assert_eq!(
            logical_size((1920, 1200), Transform::Turned90, 1.5),
            (800, 1280)
        );
        assert_eq!(
            logical_size((1920, 1200), Transform::Flipped180, 1.0),
            (1920, 1200)
        );
        assert_eq!(
            logical_size((1920, 1080), Transform::Normal, 1.75),
            (1098, 618)
        );
    }

    #[test]
    fn a_screen_goes_to_the_nearest_edge() {
        let desk = [at((0, 0), DESK)];
        assert_eq!(snap(LAPTOP, &desk, (2700, 400)), (2560, 320));
        assert_eq!(snap(LAPTOP, &desk, (-1400, 500)), (-1280, 500));
        assert_eq!(snap(LAPTOP, &desk, (300, 1600)), (300, 1440));
        // Dropped on the other one, near its top
        assert_eq!(snap(LAPTOP, &desk, (900, -300)), (900, -800));
        // Alone
        assert_eq!(snap(LAPTOP, &[], (300, 200)), (0, 0));
    }

    #[test]
    fn edges_and_middles_line_up_when_they_nearly_do() {
        let desk = [at((0, 0), DESK)];
        assert_eq!(snap(LAPTOP, &desk, (2600, 30)), (2560, 0));
        assert_eq!(snap(LAPTOP, &desk, (2600, 700)), (2560, 640));
        assert_eq!(snap(LAPTOP, &desk, (600, 1500)), (640, 1440));
        assert_eq!(snap(LAPTOP, &desk, (2600, 160)), (2560, 160));
    }

    #[test]
    fn a_corner_is_not_enough() {
        let desk = [at((0, 0), DESK)];
        let place = at(snap(LAPTOP, &desk, (2600, 1500)), LAPTOP);
        assert!(place.touches(&desk[0]) && !place.overlaps(&desk[0]));
        assert!(!at((2560, 1440), LAPTOP).touches(&desk[0]));
    }

    #[test]
    fn a_screen_goes_where_nothing_is_in_the_way() {
        let row = [
            at((0, 0), LAPTOP),
            at((1280, 0), LAPTOP),
            at((2560, 0), LAPTOP),
        ];
        for x in (-1500..4500).step_by(170) {
            for y in (-1000..1800).step_by(170) {
                let mut screens = row.to_vec();
                screens.push(at((x, y), DESK));
                settle(&mut screens, Some(3));
                check(&screens);
            }
        }
    }

    #[test]
    fn the_arrows_go_around_the_others() {
        let desk = [at((0, 0), DESK)];
        let right = at((2560, 0), LAPTOP);
        assert_eq!(place_beside(right, &desk, Side::Left), (-1280, 0));
        let below = place_beside(right, &desk, Side::Below);
        assert_eq!(below.1, 1440);
        assert!(at(below, LAPTOP).touches(&desk[0]));
        assert_eq!(place_beside(right, &desk, Side::Above).1, -800);
        // It is there already
        assert_eq!(place_beside(right, &desk, Side::Right), (2560, 0));
        assert_eq!(place_beside(right, &[], Side::Left), (2560, 0));
    }

    #[test]
    fn the_neighbours_follow_a_screen_that_changes_size() {
        let mut screens = [
            at((0, 0), DESK),
            at((2560, 0), LAPTOP),
            at((0, 1440), LAPTOP),
        ];
        resize(&mut screens, 0, (1280, 720));
        settle(&mut screens, None);
        assert_eq!(positions(&screens), [(0, 0), (1280, 0), (0, 720)]);
        check(&screens);
        resize(&mut screens, 0, DESK);
        settle(&mut screens, None);
        assert_eq!(positions(&screens), [(0, 0), (2560, 0), (0, 1440)]);
    }

    #[test]
    fn a_neighbour_that_comes_loose_is_joined_again() {
        // Next to the lower half, which goes away
        let mut screens = [at((0, 0), DESK), at((2560, 1000), LAPTOP)];
        resize(&mut screens, 0, (1280, 720));
        settle(&mut screens, None);
        check(&screens);
    }

    #[test]
    fn the_outer_two_of_three_are_joined() {
        let mut screens = [at((0, 0), LAPTOP), at((3840, 0), LAPTOP)];
        settle(&mut screens, None);
        assert_eq!(positions(&screens), [(0, 0), (1280, 0)]);
        // Moving the one in the middle does the same
        let mut screens = [
            at((0, 0), LAPTOP),
            at((1280, 900), LAPTOP),
            at((2560, 0), LAPTOP),
        ];
        settle(&mut screens, Some(1));
        check(&screens);
        assert_eq!(screens[2].position(), (1280, 0));
    }

    #[test]
    fn what_is_fine_stays() {
        let screens = [
            at((0, 200), LAPTOP),
            at((1280, 0), DESK),
            at((3840, 1000), LAPTOP),
        ];
        let mut settled = screens;
        settle(&mut settled, None);
        assert_eq!(settled, screens);
    }

    #[test]
    fn the_desktop_starts_at_the_origin() {
        let mut screens = [at((0, 0), LAPTOP), at((-2560, -300), DESK)];
        settle(&mut screens, Some(1));
        assert_eq!(positions(&screens), [(2560, 320), (0, 0)]);
        settle(&mut [], None);
    }
}
