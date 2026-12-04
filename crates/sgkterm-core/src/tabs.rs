// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An ordered set of tabs, one of which is active.

/// The tabs of a window.
#[derive(Debug, Clone)]
pub struct Tabs<T> {
    items: Vec<T>,
    active: usize,
}

impl<T> Default for Tabs<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            active: 0,
        }
    }
}

impl<T> Tabs<T> {
    /// Adds a tab at the end and makes it active.
    pub fn open(&mut self, item: T) {
        self.items.push(item);
        self.active = self.items.len() - 1;
    }

    /// Adds a tab after the active one and makes it active.
    pub fn open_next(&mut self, item: T) {
        let rank = (self.active + 1).min(self.items.len());
        self.items.insert(rank, item);
        self.active = rank;
    }

    /// Removes a tab. The active tab stays active unless it is the one removed,
    /// in which case its successor, or else its predecessor, takes its place.
    pub fn close(&mut self, index: usize) -> Option<T> {
        if index >= self.items.len() {
            return None;
        }
        let item = self.items.remove(index);
        if index < self.active || self.active == self.items.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(item)
    }

    /// Makes a tab active. An index without a tab changes nothing.
    pub fn select(&mut self, index: usize) {
        if index < self.items.len() {
            self.active = index;
        }
    }

    /// Moves a tab to another rank, the others closing the gap. The active tab
    /// stays active. A rank without a tab changes nothing.
    pub fn relocate(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        self.active = if self.active == from {
            to
        } else {
            // Taken out before it, put back before it.
            let without = self.active - usize::from(from < self.active);
            without + usize::from(to <= without)
        };
    }

    /// Activates the following tab, the first one after the last.
    pub fn next(&mut self) {
        self.step(1);
    }

    /// Activates the preceding tab, the last one before the first.
    pub fn previous(&mut self) {
        self.step(self.items.len().saturating_sub(1));
    }

    fn step(&mut self, forward: usize) {
        if !self.items.is_empty() {
            self.active = (self.active + forward) % self.items.len();
        }
    }

    /// The active tab, if there is any tab.
    pub fn active(&self) -> Option<&T> {
        self.items.get(self.active)
    }

    /// The active tab, to be changed.
    pub fn active_mut(&mut self) -> Option<&mut T> {
        self.items.get_mut(self.active)
    }

    /// The tabs in order, to be changed.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.items.iter_mut()
    }

    /// Position of the active tab.
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// Number of tabs.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether no tab is left.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The tabs in order.
    pub fn iter(&self) -> impl Iterator<Item = &T> {
        self.items.iter()
    }
}

/// The first of the tabs in sight when only `fit` of `count` have room, at
/// least one: those holding the tab `shown`, as close as can be to those that
/// started at `before`.
pub fn first_in_sight(count: usize, shown: usize, fit: usize, before: usize) -> usize {
    let fit = fit.max(1);
    before.min(count.saturating_sub(fit)).min(shown).max(
        (shown + 1)
            .saturating_sub(fit)
            .min(count.saturating_sub(fit)),
    )
}

/// The rank from 1 to 9 a key stands for when pressed with Command: the digit it
/// types, or the digit of the same key on keyboards that only reach digits with
/// Shift, as French ones do. `typed_for` gives what the keyboard types on the key
/// where a United States one types a character.
pub fn rank_of_key(key: &str, typed_for: impl Fn(char) -> Option<char>) -> Option<usize> {
    let mut characters = key.chars();
    let (Some(typed), None) = (characters.next(), characters.next()) else {
        return None;
    };
    let rank = if typed.is_ascii_digit() {
        typed
    } else {
        ('1'..='9').find(|&digit| typed_for(digit) == Some(typed))?
    };
    rank.to_digit(10)
        .filter(|&rank| rank > 0)
        .map(|rank| rank as usize)
}

/// What a tab holding several panes is called, from their names in order: the
/// first two different ones, how many panes share each, and how many panes are
/// left unnamed. Nothing without a name.
pub fn title(names: &[&str]) -> Option<String> {
    let mut named: Vec<(&str, usize)> = Vec::new();
    for &name in names {
        match named.iter_mut().find(|(own, _)| *own == name) {
            Some((_, count)) => *count += 1,
            None => named.push((name, 1)),
        }
    }
    let shown: Vec<String> = named
        .iter()
        .take(2)
        .map(|&(name, count)| match count {
            1 => name.to_owned(),
            _ => format!("{name} ×{count}"),
        })
        .collect();
    let more: usize = named.iter().skip(2).map(|(_, count)| count).sum();
    let title = shown.join(", ");
    match more {
        0 => (!title.is_empty()).then_some(title),
        _ => Some(format!("{title} +{more}")),
    }
}
