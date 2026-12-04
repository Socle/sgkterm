// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panes of a tab and the divisions between them.
//!
//! Areas are fractions of the whole tab, so that a window of any size draws the
//! same arrangement. Sizes in cells are only needed to refuse what would make a
//! pane too small.

use crate::terminal::{LEAST_COLUMNS, TerminalSize};

/// Fewest columns and rows a division may leave to a pane.
const COLUMNS: f32 = LEAST_COLUMNS as f32;
const ROWS: f32 = 5.0;
/// The height of a cell for one of its width, roughly.
const CELL_SHAPE: f32 = 2.2;
/// Rounding of the fractions.
const NEAR: f32 = 1e-4;

/// What designates a pane in its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PaneId(u64);

/// The way panes follow one another in a division.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side.
    Columns,
    /// One above the other.
    Rows,
}

impl Axis {
    fn other(self) -> Self {
        match self {
            Self::Columns => Self::Rows,
            Self::Rows => Self::Columns,
        }
    }

    /// The least a pane takes along this axis, in cells.
    fn least(self, room: TerminalSize) -> f32 {
        match self {
            Self::Columns => COLUMNS / f32::from(room.columns),
            Self::Rows => ROWS / f32::from(room.rows),
        }
    }
}

/// A way from a pane to its neighbour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Upwards.
    Up,
    /// Downwards.
    Down,
}

impl Direction {
    /// The way a pane is divided to put something on this side of it, and
    /// whether that comes before what is there.
    fn cut(self) -> (Axis, bool) {
        match self {
            Self::Left => (Axis::Columns, true),
            Self::Right => (Axis::Columns, false),
            Self::Up => (Axis::Rows, true),
            Self::Down => (Axis::Rows, false),
        }
    }
}

/// A part of a tab, in fractions of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// From the left edge.
    pub x: f32,
    /// From the top edge.
    pub y: f32,
    /// Its width.
    pub width: f32,
    /// Its height.
    pub height: f32,
}

impl Area {
    const WHOLE: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };

    fn start(self, axis: Axis) -> f32 {
        match axis {
            Axis::Columns => self.x,
            Axis::Rows => self.y,
        }
    }

    fn extent(self, axis: Axis) -> f32 {
        match axis {
            Axis::Columns => self.width,
            Axis::Rows => self.height,
        }
    }

    /// The half of this area lying on one of its sides.
    pub fn half(self, side: Direction) -> Self {
        let (axis, before) = side.cut();
        let extent = self.extent(axis) / 2.0;
        let start = self.start(axis) + if before { 0.0 } else { extent };
        self.along(axis, start, extent)
    }

    /// The part from `start` and of `extent` along an axis.
    fn along(self, axis: Axis, start: f32, extent: f32) -> Self {
        match axis {
            Axis::Columns => Self {
                x: start,
                width: extent,
                ..self
            },
            Axis::Rows => Self {
                y: start,
                height: extent,
                ..self
            },
        }
    }
}

/// What designates a divider until the arrangement changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividerId {
    /// The ranks leading from the whole to the division.
    path: Vec<usize>,
    /// The rank of the part before the divider.
    boundary: usize,
}

/// A line between two parts of a division, which can be moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// What designates it.
    pub id: DividerId,
    /// How the parts it separates follow one another.
    pub axis: Axis,
    /// Where it is along the axis, in fractions of the tab.
    pub position: f32,
    /// The area of the division it belongs to.
    pub span: Area,
}

/// Why no pane was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// A pane would have fewer than 20 columns or 5 rows.
    TooSmall,
    /// The tab holds as many panes as it may.
    Full,
    /// The pane it was to go to was closed meanwhile.
    Gone,
}

#[derive(Debug, Clone)]
enum Node<T> {
    Pane(PaneId, T),
    /// At least two parts, with their shares, which add up to one.
    Division(Axis, Vec<(f32, Node<T>)>),
}

impl<T> Node<T> {
    /// The ranks leading to a pane.
    fn path(&self, id: PaneId) -> Option<Vec<usize>> {
        match self {
            Self::Pane(own, _) => (*own == id).then(Vec::new),
            Self::Division(_, parts) => parts.iter().enumerate().find_map(|(rank, (_, part))| {
                let mut path = part.path(id)?;
                path.insert(0, rank);
                Some(path)
            }),
        }
    }

    fn at(&mut self, path: &[usize]) -> Option<&mut Self> {
        match path.split_first() {
            None => Some(self),
            Some((&rank, rest)) => match self {
                Self::Pane(..) => None,
                Self::Division(_, parts) => parts.get_mut(rank)?.1.at(rest),
            },
        }
    }

    /// Every pane with its area, in reading order of the divisions.
    fn panes<'a>(&'a self, area: Area, found: &mut Vec<(PaneId, &'a T, Area)>) {
        match self {
            Self::Pane(id, content) => found.push((*id, content, area)),
            Self::Division(axis, parts) => {
                let mut start = area.start(*axis);
                for (share, part) in parts {
                    let extent = area.extent(*axis) * share;
                    part.panes(area.along(*axis, start, extent), found);
                    start += extent;
                }
            }
        }
    }

    fn dividers(&self, area: Area, path: &mut Vec<usize>, found: &mut Vec<Divider>) {
        let Self::Division(axis, parts) = self else {
            return;
        };
        let mut start = area.start(*axis);
        for (rank, (share, part)) in parts.iter().enumerate() {
            let extent = area.extent(*axis) * share;
            if rank + 1 < parts.len() {
                found.push(Divider {
                    id: DividerId {
                        path: path.clone(),
                        boundary: rank,
                    },
                    axis: *axis,
                    position: start + extent,
                    span: area,
                });
            }
            path.push(rank);
            part.dividers(area.along(*axis, start, extent), path, found);
            path.pop();
            start += extent;
        }
    }

    /// The least this part takes along an axis, in fractions of the tab.
    fn least(&self, axis: Axis, room: TerminalSize) -> f32 {
        match self {
            Self::Pane(..) => axis.least(room),
            Self::Division(own, parts) => {
                let parts = parts.iter().map(|(_, part)| part.least(axis, room));
                if *own == axis {
                    parts.sum()
                } else {
                    parts.fold(0.0, f32::max)
                }
            }
        }
    }

    /// The number of panes held.
    fn count(&self) -> usize {
        match self {
            Self::Pane(..) => 1,
            Self::Division(_, parts) => parts.iter().map(|(_, part)| part.count()).sum(),
        }
    }

    /// Whether the shares of every division follow the panes of its parts.
    fn is_even(&self) -> bool {
        let Self::Division(_, parts) = self else {
            return true;
        };
        let count = self.count() as f32;
        parts.iter().all(|(share, part)| {
            (share - part.count() as f32 / count).abs() < NEAR && part.is_even()
        })
    }

    /// Whether every pane keeps its smallest size once evened.
    fn evened_fits(&self, area: Area, room: TerminalSize) -> bool {
        let Self::Division(axis, parts) = self else {
            return [Axis::Columns, Axis::Rows]
                .into_iter()
                .all(|axis| area.extent(axis) + NEAR >= axis.least(room));
        };
        let count = self.count() as f32;
        let mut start = area.start(*axis);
        parts.iter().all(|(_, part)| {
            let extent = area.extent(*axis) * part.count() as f32 / count;
            let own = area.along(*axis, start, extent);
            start += extent;
            part.evened_fits(own, room)
        })
    }

    fn even_out(&mut self) {
        let count = self.count() as f32;
        if let Self::Division(_, parts) = self {
            for (share, part) in parts {
                *share = part.count() as f32 / count;
                part.even_out();
            }
        }
    }

    /// The panes of each row, when these are rows of panes side by side.
    fn rows(&self) -> Option<Vec<usize>> {
        let line = |node: &Self| match node {
            Self::Pane(..) => Some(1),
            Self::Division(Axis::Columns, parts) => parts
                .iter()
                .all(|(_, part)| matches!(part, Self::Pane(..)))
                .then_some(parts.len()),
            Self::Division(Axis::Rows, _) => None,
        };
        match self {
            Self::Division(Axis::Rows, parts) => parts.iter().map(|(_, part)| line(part)).collect(),
            one => Some(vec![line(one)?]),
        }
    }

    /// The panes alone, in the order of the divisions.
    fn dismantle(self, panes: &mut Vec<Self>) {
        match self {
            pane @ Self::Pane(..) => panes.push(pane),
            Self::Division(_, parts) => {
                for (_, part) in parts {
                    part.dismantle(panes);
                }
            }
        }
    }

    /// Replaces divisions of one part by that part, and joins divisions to the
    /// ones of the same axis holding them.
    fn tidy(self) -> Self {
        let Self::Division(axis, parts) = self else {
            return self;
        };
        let mut tidied = Vec::with_capacity(parts.len());
        for (share, part) in parts {
            match part.tidy() {
                Self::Division(inner, parts) if inner == axis => {
                    tidied.extend(parts.into_iter().map(|(own, part)| (own * share, part)));
                }
                part => tidied.push((share, part)),
            }
        }
        if tidied.len() == 1
            && let Some((_, only)) = tidied.pop()
        {
            return only;
        }
        Self::Division(axis, tidied)
    }

    /// The same panes under identifiers taken from `next`, noting what the
    /// pane `wanted` became.
    fn renumber(self, next: &mut u64, wanted: PaneId, found: &mut PaneId) -> Self {
        match self {
            Self::Pane(own, content) => {
                let id = PaneId(*next);
                *next += 1;
                if own == wanted {
                    *found = id;
                }
                Self::Pane(id, content)
            }
            Self::Division(axis, parts) => Self::Division(
                axis,
                parts
                    .into_iter()
                    .map(|(share, part)| (share, part.renumber(next, wanted, found)))
                    .collect(),
            ),
        }
    }

    /// Takes a pane out, giving its share to the part before it, or else after.
    fn take(self, id: PaneId, taken: &mut Option<T>) -> Option<Self> {
        match self {
            Self::Pane(own, content) if own == id => {
                *taken = Some(content);
                None
            }
            pane @ Self::Pane(..) => Some(pane),
            Self::Division(axis, parts) => {
                let mut kept: Vec<(f32, Self)> = Vec::with_capacity(parts.len());
                let mut freed = 0.0;
                for (share, part) in parts {
                    match part.take(id, taken) {
                        Some(part) => {
                            kept.push((share + freed, part));
                            freed = 0.0;
                        }
                        None => match kept.last_mut() {
                            Some(before) => before.0 += share,
                            None => freed = share,
                        },
                    }
                }
                Some(Self::Division(axis, kept))
            }
        }
    }
}

/// An arrangement without what designates its panes: what is kept of it, and
/// what it is rebuilt from.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape<T> {
    /// One pane.
    Pane(T),
    /// Parts following one another along an axis, with their shares.
    Division(Axis, Vec<(f32, Shape<T>)>),
}

impl<T> Shape<T> {
    /// The same arrangement, holding what `change` makes of each pane, in order.
    pub fn map<U>(self, change: &mut impl FnMut(T) -> U) -> Shape<U> {
        match self {
            Self::Pane(content) => Shape::Pane(change(content)),
            Self::Division(axis, parts) => Shape::Division(
                axis,
                parts
                    .into_iter()
                    .map(|(share, part)| (share, part.map(change)))
                    .collect(),
            ),
        }
    }
}

impl<T: Clone> Node<T> {
    fn shape(&self) -> Shape<T> {
        match self {
            Self::Pane(_, content) => Shape::Pane(content.clone()),
            Self::Division(axis, parts) => Shape::Division(
                *axis,
                parts
                    .iter()
                    .map(|(share, part)| (*share, part.shape()))
                    .collect(),
            ),
        }
    }
}

impl<T> Node<T> {
    /// The panes of a shape, numbered from `next`; `None` when a division has no
    /// part or a share is not a part of something.
    fn from_shape(shape: Shape<T>, next: &mut u64) -> Option<Self> {
        Some(match shape {
            Shape::Pane(content) => {
                // Beyond this, the shape holds no tab: no need to go on.
                if *next >= Arrangement::<T>::LIMIT as u64 {
                    return None;
                }
                *next += 1;
                Self::Pane(PaneId(*next - 1), content)
            }
            Shape::Division(axis, parts) => {
                let whole: f32 = parts.iter().map(|(share, _)| share).sum();
                let sound = |share: f32| share.is_finite() && share > 0.0;
                if !sound(whole) || !parts.iter().all(|&(share, _)| sound(share)) {
                    return None;
                }
                let parts = parts
                    .into_iter()
                    .map(|(share, part)| Some((share / whole, Self::from_shape(part, next)?)))
                    .collect::<Option<Vec<_>>>()?;
                Self::Division(axis, parts)
            }
        })
    }
}

/// The panes of a tab, one of which has the keyboard.
///
/// While each pane holds as much of the tab as the others, adding and closing
/// panes keeps it so, as far as their smallest size allows. Sizes set with a
/// divider are left alone until [`Arrangement::balance`] is asked for.
#[derive(Debug, Clone)]
pub struct Arrangement<T> {
    /// Always there: absent only while it is being rebuilt.
    root: Option<Node<T>>,
    focused: PaneId,
    next: u64,
}

impl<T> Arrangement<T> {
    /// Most panes of a tab.
    pub const LIMIT: usize = 16;

    /// A tab of one pane.
    pub fn new(content: T) -> Self {
        let id = PaneId(0);
        Self {
            root: Some(Node::Pane(id, content)),
            focused: id,
            next: 1,
        }
    }

    /// Several panes side by side in rows, as even as their number and the
    /// `room` allow, the first one focused. `None` without a pane, or with
    /// more than a tab holds.
    pub fn grid(contents: Vec<T>, room: TerminalSize) -> Option<Self> {
        let count = contents.len();
        if count == 0 || count > Self::LIMIT {
            return None;
        }
        let rows = rows_fitting(count, room).unwrap_or_else(|| squarest(count));
        let mut next = 0;
        let panes = contents.into_iter().map(|content| {
            next += 1;
            Node::Pane(PaneId(next - 1), content)
        });
        let root = tiled(panes.collect(), &rows)?;
        let mut grid = Self {
            root: Some(root),
            focused: PaneId(0),
            next,
        };
        grid.balance(room);
        Some(grid)
    }

    /// The panes arranged as a shape says, the first one focused. `None` when
    /// it holds no pane, more than a tab, or a share that is none.
    pub fn from_shape(shape: Shape<T>) -> Option<Self> {
        let mut next = 0;
        let root = Node::from_shape(shape, &mut next)?.tidy();
        Some(Self {
            root: Some(root),
            focused: PaneId(0),
            next,
        })
    }

    /// The arrangement as it can be kept.
    pub fn shape(&self) -> Shape<T>
    where
        T: Clone,
    {
        self.root
            .as_ref()
            .expect("a tab keeps at least one pane")
            .shape()
    }

    /// How many panes each tab takes when `count` are spread over tabs in
    /// `room`: as many as fit there, at least one.
    pub fn per_tab(count: usize, room: TerminalSize) -> usize {
        (1..=count.min(Self::LIMIT))
            .rev()
            .find(|&each| Self::grid_fits(each, room))
            .unwrap_or(1)
    }

    /// Whether a grid of so many panes leaves each its smallest size.
    pub fn grid_fits(count: usize, room: TerminalSize) -> bool {
        (1..=Self::LIMIT).contains(&count) && rows_fitting(count, room).is_some()
    }

    /// Whether each pane holds the part of the tab the others hold, as far as
    /// the divisions say.
    pub fn is_even(&self) -> bool {
        self.root.as_ref().is_none_or(Node::is_even)
    }

    /// Gives each pane as much of the tab as the others, in its place, and says
    /// whether it could: nothing changes when one would be too small.
    pub fn balance(&mut self, room: TerminalSize) -> bool {
        let Some(root) = &mut self.root else {
            return false;
        };
        let fits = root.evened_fits(Area::WHOLE, room);
        if fits {
            root.even_out();
        }
        fits
    }

    /// Whether the panes are even, in rows such as [`Arrangement::grid`] makes.
    fn is_grid(&self) -> bool {
        let rows = self.root.as_ref().and_then(Node::rows);
        self.is_even() && rows.is_some_and(|rows| candidates(self.len()).contains(&rows))
    }

    /// Arranges the panes, with `new` after them, as a grid fitting the room;
    /// says whether there is one.
    fn tile(&mut self, new: Option<(PaneId, T)>, room: TerminalSize) -> bool {
        let count = self.len() + usize::from(new.is_some());
        let Some(rows) = rows_fitting(count, room) else {
            return false;
        };
        let Some(root) = self.root.take() else {
            return false;
        };
        let mut panes = Vec::with_capacity(count);
        root.dismantle(&mut panes);
        panes.extend(new.map(|(id, content)| Node::Pane(id, content)));
        self.root = tiled(panes, &rows);
        self.balance(room);
        true
    }

    fn placed(&self) -> Vec<(PaneId, &T, Area)> {
        let mut found = Vec::new();
        if let Some(root) = &self.root {
            root.panes(Area::WHOLE, &mut found);
        }
        found
    }

    /// The number of panes.
    pub fn len(&self) -> usize {
        self.placed().len()
    }

    /// Never: a tab keeps at least one pane.
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// The panes, in the order of the divisions.
    pub fn panes(&self) -> impl Iterator<Item = (PaneId, &T)> {
        self.placed()
            .into_iter()
            .map(|(id, content, _)| (id, content))
    }

    /// Where each pane is.
    pub fn areas(&self) -> Vec<(PaneId, Area)> {
        self.placed()
            .into_iter()
            .map(|(id, _, area)| (id, area))
            .collect()
    }

    /// The pane that has the keyboard.
    pub fn focused(&self) -> PaneId {
        self.focused
    }

    /// What the focused pane holds.
    pub fn focused_content(&self) -> &T {
        self.get(self.focused)
            .expect("the focused pane is always there")
    }

    /// What a pane holds.
    pub fn get(&self, id: PaneId) -> Option<&T> {
        self.panes()
            .find_map(|(own, content)| (own == id).then_some(content))
    }

    /// The first pane whose content answers.
    pub fn find(&self, mut wanted: impl FnMut(&T) -> bool) -> Option<PaneId> {
        self.panes()
            .find_map(|(id, content)| wanted(content).then_some(id))
    }

    /// Gives the keyboard to a pane; says whether it is one.
    pub fn focus(&mut self, id: PaneId) -> bool {
        let known = self.get(id).is_some();
        if known {
            self.focused = id;
        }
        known
    }

    /// Gives the keyboard to the neighbour of the focused pane: the nearest in
    /// that direction, then the one sharing the longest edge, then the first.
    pub fn focus_towards(&mut self, towards: Direction) -> bool {
        let areas = self.areas();
        let Some(&(_, from)) = areas.iter().find(|(id, _)| *id == self.focused) else {
            return false;
        };
        let (axis, forward) = match towards {
            Direction::Left => (Axis::Columns, false),
            Direction::Right => (Axis::Columns, true),
            Direction::Up => (Axis::Rows, false),
            Direction::Down => (Axis::Rows, true),
        };
        let across = axis.other();
        let end = |area: Area, axis| area.start(axis) + area.extent(axis);
        let mut best: Option<(f32, f32, PaneId)> = None;
        for &(id, area) in &areas {
            let gap = if forward {
                area.start(axis) - end(from, axis)
            } else {
                from.start(axis) - end(area, axis)
            };
            let shared = end(area, across).min(end(from, across))
                - area.start(across).max(from.start(across));
            if id == self.focused || gap < -NEAR || shared <= NEAR {
                continue;
            }
            let nearer = best.is_none_or(|(nearest, longest, _)| {
                gap < nearest - NEAR || (gap < nearest + NEAR && shared > longest + NEAR)
            });
            if nearer {
                best = Some((gap, shared, id));
            }
        }
        best.is_some_and(|(_, _, id)| self.focus(id))
    }

    /// Whether a pane may be divided along an axis, in a tab of `room` cells.
    fn divisible(&self, id: PaneId, axis: Axis, room: TerminalSize) -> bool {
        self.areas()
            .iter()
            .any(|&(own, area)| own == id && area.extent(axis) / 2.0 + NEAR >= axis.least(room))
    }

    /// Divides a pane, and focuses the new one.
    fn divide(&mut self, id: PaneId, axis: Axis, content: T, room: TerminalSize) -> PaneId {
        let even = self.is_even();
        let new = PaneId(self.next);
        self.next += 1;
        let path = self.root.as_ref().and_then(|root| root.path(id));
        let (Some(mut root), Some(path)) = (self.root.take(), path) else {
            unreachable!("a pane to divide is in the tab");
        };
        if let Some(node) = root.at(&path) {
            // A division of one pane along the axis, joined to the one holding
            // it by the tidying when both share that axis.
            let empty = Node::Division(axis, Vec::new());
            let pane = std::mem::replace(node, empty);
            *node = evenly(axis, vec![pane, Node::Pane(new, content)]);
        }
        self.root = Some(root.tidy());
        self.focused = new;
        if even {
            self.balance(room);
        }
        new
    }

    fn check_room(&self) -> Result<(), Refusal> {
        if self.len() >= Self::LIMIT {
            Err(Refusal::Full)
        } else {
            Ok(())
        }
    }

    /// Divides the focused pane along an axis, in a tab of `room` cells.
    pub fn split(&mut self, axis: Axis, content: T, room: TerminalSize) -> Result<PaneId, Refusal> {
        self.check_room()?;
        if !self.divisible(self.focused, axis, room) {
            return Err(Refusal::TooSmall);
        }
        Ok(self.divide(self.focused, axis, content, room))
    }

    /// Opens a pane beside the focused one, or below it when the width is
    /// lacking.
    pub fn beside(&mut self, content: T, room: TerminalSize) -> Result<PaneId, Refusal> {
        self.check_room()?;
        let axis = [Axis::Columns, Axis::Rows]
            .into_iter()
            .find(|&axis| self.divisible(self.focused, axis, room))
            .ok_or(Refusal::TooSmall)?;
        Ok(self.divide(self.focused, axis, content, room))
    }

    /// Adds a pane: a grid is tiled again with it, and otherwise the largest
    /// pane is divided along its longer side, or else the other one.
    pub fn add(&mut self, content: T, room: TerminalSize) -> Result<PaneId, Refusal> {
        self.check_room()?;
        if self.is_grid() && rows_fitting(self.len() + 1, room).is_some() {
            let new = PaneId(self.next);
            self.next += 1;
            self.tile(Some((new, content)), room);
            self.focused = new;
            return Ok(new);
        }
        let width = |area: Area| area.width * f32::from(room.columns);
        let height = |area: Area| area.height * f32::from(room.rows) * CELL_SHAPE;
        let mut largest = self.areas();
        // A stable order: of panes as large, the first comes first.
        largest.sort_by(|a, b| {
            let size = |area: Area| (area.width * area.height * 10_000.0).round();
            size(b.1).total_cmp(&size(a.1))
        });
        let chosen = largest.into_iter().find_map(|(id, area)| {
            let longer = if width(area) >= height(area) {
                Axis::Columns
            } else {
                Axis::Rows
            };
            [longer, longer.other()]
                .into_iter()
                .find(|&axis| self.divisible(id, axis, room))
                .map(|axis| (id, axis))
        });
        let (id, axis) = chosen.ok_or(Refusal::TooSmall)?;
        Ok(self.divide(id, axis, content, room))
    }

    /// The pane holding a point, in fractions of the tab, and the side of it
    /// the point is nearest to.
    pub fn side_at(&self, x: f32, y: f32) -> Option<(PaneId, Direction)> {
        let (id, area) = self.areas().into_iter().find(|(_, area)| {
            (area.x..=area.x + area.width).contains(&x)
                && (area.y..=area.y + area.height).contains(&y)
        })?;
        let across = (x - area.x) / area.width;
        let down = (y - area.y) / area.height;
        [
            (across, Direction::Left),
            (1.0 - across, Direction::Right),
            (down, Direction::Up),
            (1.0 - down, Direction::Down),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, side)| (id, side))
    }

    /// Puts the panes of another arrangement in a pane, or on one of its sides,
    /// and gives the keyboard to the one that had it among them. Gives back what
    /// the replaced pane held. Nothing changes when they do not fit.
    fn graft(
        &mut self,
        id: PaneId,
        side: Option<Direction>,
        other: &Self,
        room: TerminalSize,
    ) -> Result<Option<T>, Refusal>
    where
        T: Clone,
    {
        let path = self
            .root
            .as_ref()
            .and_then(|root| root.path(id))
            .ok_or(Refusal::Gone)?;
        if self.len() + other.len() - usize::from(side.is_none()) > Self::LIMIT {
            return Err(Refusal::Full);
        }
        let mut grown = self.clone();
        let first = grown.next;
        let mut focused = PaneId(first);
        let (Some(mut root), Some(guest)) = (grown.root.take(), other.root.clone()) else {
            unreachable!("a tab keeps at least one pane");
        };
        let guest = guest.renumber(&mut grown.next, other.focused, &mut focused);
        let mut replaced = None;
        if let Some(node) = root.at(&path) {
            let host = std::mem::replace(node, Node::Division(Axis::Columns, Vec::new()));
            *node = match side {
                None => {
                    if let Node::Pane(_, content) = host {
                        replaced = Some(content);
                    }
                    guest
                }
                Some(side) => {
                    let (axis, before) = side.cut();
                    let parts = if before {
                        vec![guest, host]
                    } else {
                        vec![host, guest]
                    };
                    evenly(axis, parts)
                }
            };
        }
        grown.root = Some(root.tidy());
        grown.focused = focused;
        // A single pane taking the place of one divides nothing.
        let divided = side.is_some() || other.len() > 1;
        let small = |area: Area| {
            [Axis::Columns, Axis::Rows]
                .into_iter()
                .any(|axis| area.extent(axis) + NEAR < axis.least(room))
        };
        let touched = |own: PaneId| own.0 >= first || own == id;
        if divided
            && grown
                .areas()
                .into_iter()
                .any(|(own, area)| touched(own) && small(area))
        {
            return Err(Refusal::TooSmall);
        }
        if self.is_even() {
            grown.balance(room);
        }
        *self = grown;
        Ok(replaced)
    }

    /// Puts the panes of another arrangement on one side of a pane.
    pub fn join(
        &mut self,
        id: PaneId,
        side: Direction,
        other: &Self,
        room: TerminalSize,
    ) -> Result<(), Refusal>
    where
        T: Clone,
    {
        self.graft(id, Some(side), other, room).map(drop)
    }

    /// Replaces a pane by the panes of another arrangement, and gives back what
    /// it held.
    pub fn fill(&mut self, id: PaneId, other: &Self, room: TerminalSize) -> Result<T, Refusal>
    where
        T: Clone,
    {
        self.graft(id, None, other, room)?.ok_or(Refusal::Gone)
    }

    /// Removes a pane, unless it is the only one. When it had the keyboard, the
    /// one before it takes it, or else the one after. The panes of a grid are
    /// tiled again; others keep their places.
    pub fn close(&mut self, id: PaneId, room: TerminalSize) -> Option<T> {
        let order: Vec<PaneId> = self.panes().map(|(id, _)| id).collect();
        let rank = order.iter().position(|&own| own == id)?;
        if order.len() == 1 {
            return None;
        }
        let even = self.is_even();
        let grid = self.is_grid();
        let mut taken = None;
        let root = self.root.take()?;
        self.root = root.take(id, &mut taken).map(Node::tidy);
        if self.focused == id {
            let next = if rank == 0 { 1 } else { rank - 1 };
            self.focused = order[next];
        }
        if even && !(grid && self.tile(None, room)) {
            self.balance(room);
        }
        taken
    }

    /// The lines between the parts of the divisions.
    pub fn dividers(&self) -> Vec<Divider> {
        let mut found = Vec::new();
        if let Some(root) = &self.root {
            root.dividers(Area::WHOLE, &mut Vec::new(), &mut found);
        }
        found
    }

    /// Moves a divider as close to a position, in fractions of the tab, as the
    /// panes on both sides allow in a tab of `room` cells.
    pub fn move_divider(&mut self, id: &DividerId, position: f32, room: TerminalSize) {
        let Some(divider) = self.dividers().into_iter().find(|one| one.id == *id) else {
            return;
        };
        let axis = divider.axis;
        let whole = divider.span.extent(axis);
        let node = self.root.as_mut().and_then(|root| root.at(&id.path));
        let Some(Node::Division(_, parts)) = node else {
            return;
        };
        let before: f32 = parts[..id.boundary].iter().map(|(share, _)| share).sum();
        let (Some((first, one)), Some((second, other))) =
            (parts.get(id.boundary), parts.get(id.boundary + 1))
        else {
            return;
        };
        let both = first + second;
        let least = one.least(axis, room) / whole;
        let most = both - other.least(axis, room) / whole;
        // Both sides are already too small to give anything.
        if least > most {
            return;
        }
        let wanted = (position - divider.span.start(axis)) / whole - before;
        let share = wanted.clamp(least, most);
        parts[id.boundary].0 = share;
        parts[id.boundary + 1].0 = both - share;
    }
}

/// So many panes shared among so many rows, the first rows taking one more
/// when they cannot all take as many.
fn shared(count: usize, rows: usize) -> Vec<usize> {
    (0..rows)
        .map(|row| count / rows + usize::from(row < count % rows))
        .collect()
}

/// The rows of the grid of so many panes with the fewest columns.
fn squarest(count: usize) -> Vec<usize> {
    let columns = (1..=count)
        .find(|side| side * side >= count)
        .unwrap_or(count);
    shared(count, count.div_ceil(columns))
}

/// The rows a grid of so many panes may have, the best first: all as long and
/// at most three times as many columns as rows, as windows are wider than tall;
/// else fewer rows than columns; else as few columns as can be.
fn candidates(count: usize) -> Vec<Vec<usize>> {
    let exact = (1..=count).rev().find(|&rows| {
        let columns = count / rows;
        count.is_multiple_of(rows) && columns >= rows && columns <= 3 * rows
    });
    let wide = (1..=count).rev().find(|&rows| rows * rows <= count);
    [exact, wide]
        .into_iter()
        .flatten()
        .map(|rows| shared(count, rows))
        .chain([squarest(count)])
        .collect()
}

/// The best rows of so many panes leaving each its smallest size in `room`.
fn rows_fitting(count: usize, room: TerminalSize) -> Option<Vec<usize>> {
    let fits = |length: usize, axis: Axis| length as f32 * axis.least(room) <= 1.0 + NEAR;
    candidates(count).into_iter().find(|rows| {
        let longest = rows.iter().copied().max().unwrap_or(0);
        fits(longest, Axis::Columns) && fits(rows.len(), Axis::Rows)
    })
}

/// Panes put in rows of the lengths given.
fn tiled<T>(panes: Vec<Node<T>>, rows: &[usize]) -> Option<Node<T>> {
    let mut panes = panes.into_iter();
    let mut lines = Vec::with_capacity(rows.len());
    for &length in rows {
        let mut line: Vec<Node<T>> = panes.by_ref().take(length).collect();
        match line.len() {
            0 => {}
            1 => lines.extend(line.pop()),
            _ => lines.push(evenly(Axis::Columns, line)),
        }
    }
    match lines.len() {
        0 | 1 => lines.pop(),
        _ => Some(evenly(Axis::Rows, lines)),
    }
}

/// A division giving as much to each part.
fn evenly<T>(axis: Axis, parts: Vec<Node<T>>) -> Node<T> {
    let share = 1.0 / parts.len() as f32;
    Node::Division(axis, parts.into_iter().map(|part| (share, part)).collect())
}
