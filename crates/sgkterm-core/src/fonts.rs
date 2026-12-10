// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The font of the terminals: the one shipped, and those the computer has.

/// Family of the font shipped with the application: JetBrains Mono without
/// ligatures, which would break the grid of a terminal.
pub const SHIPPED: &str = "JetBrains Mono NL";

/// The longest name of a font that is kept.
const LONGEST_NAME: usize = 100;

/// Whether a name can be that of a font in the settings: something a file can
/// bear and a person read.
pub fn is_font_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= LONGEST_NAME && !name.chars().any(char::is_control)
}

/// The choice of a font among a list that a few letters narrow down.
#[derive(Debug, Clone)]
pub struct FontPicker {
    /// The fonts whose letters all have the same width, the shipped one first.
    all: Vec<String>,
    /// The others, which a terminal shows badly and are only listed on request.
    others: Vec<String>,
    /// Whether the others are listed too.
    show_all: bool,
    /// What was typed to narrow the list.
    filter: String,
    /// The name highlighted, which stays while it is in the list.
    name: Option<String>,
}

impl FontPicker {
    /// The shipped font and the `installed` ones, once each, the highlight being
    /// on `chosen` when it is among them and on the shipped font when not.
    pub fn new(installed: Vec<String>, chosen: Option<&str>) -> Self {
        Self::with_others(installed, Vec::new(), chosen)
    }

    /// As [`Self::new`], with `others` the fonts whose letters differ in width:
    /// listed only once asked for, which a `chosen` one among them does.
    pub fn with_others(installed: Vec<String>, others: Vec<String>, chosen: Option<&str>) -> Self {
        let mut fixed: Vec<String> = installed
            .into_iter()
            .filter(|name| name != SHIPPED && is_font_name(name))
            .collect();
        fixed.sort_by_key(|name| name.to_lowercase());
        fixed.dedup();
        let mut all = vec![SHIPPED.to_owned()];
        all.extend(fixed);
        let mut others: Vec<String> = others
            .into_iter()
            .filter(|name| is_font_name(name) && !all.contains(name))
            .collect();
        others.sort_by_key(|name| name.to_lowercase());
        others.dedup();
        let asks_for_all = chosen.is_some_and(|chosen| others.iter().any(|name| name == chosen));
        let name = chosen
            .filter(|chosen| all.iter().chain(&others).any(|name| name == chosen))
            .unwrap_or(SHIPPED)
            .to_owned();
        Self {
            all,
            others,
            show_all: asks_for_all,
            filter: String::new(),
            name: Some(name),
        }
    }

    /// Whether the fonts whose letters differ in width are listed too.
    pub fn shows_all(&self) -> bool {
        self.show_all
    }

    /// Lists, or no longer lists, the fonts whose letters differ in width.
    pub fn set_show_all(&mut self, show_all: bool) {
        self.show_all = show_all;
        self.keep_in_view();
    }

    /// Whether the font of this name has the letters of one width, as a terminal
    /// needs. Those that are not listed are told as not having them.
    pub fn is_fixed_width(&self, name: &str) -> bool {
        self.all.iter().any(|known| known == name)
    }

    /// The fonts the typed letters keep, in order.
    pub fn names(&self) -> Vec<&str> {
        let wanted = self.filter.to_lowercase();
        let others: &[String] = if self.show_all { &self.others } else { &[] };
        // The shipped font stays first, the rest in one order.
        let mut listed: Vec<&str> = self.all.iter().chain(others).map(String::as_str).collect();
        listed[1..].sort_by_key(|name| name.to_lowercase());
        listed.retain(|name| name.to_lowercase().contains(&wanted));
        listed
    }

    /// What is typed.
    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// The place of the highlighted font among those listed.
    pub fn selected(&self) -> usize {
        let names = self.names();
        self.name
            .as_deref()
            .and_then(|wanted| names.iter().position(|name| *name == wanted))
            .unwrap_or_default()
    }

    /// The highlighted font; none when the letters typed keep none.
    pub fn selected_name(&self) -> Option<&str> {
        self.names().get(self.selected()).copied()
    }

    /// The font to keep in the settings: none for the shipped one, which is what
    /// no setting gives.
    pub fn choice(&self) -> Option<String> {
        self.selected_name()
            .filter(|name| *name != SHIPPED)
            .map(str::to_owned)
    }

    /// Highlights the font of this place in the list, if there is one.
    pub fn select(&mut self, rank: usize) {
        if let Some(name) = self.names().get(rank) {
            self.name = Some((*name).to_owned());
        }
    }

    /// Highlights the next font.
    pub fn next(&mut self) {
        self.select(self.selected() + 1);
    }

    /// Highlights the previous font.
    pub fn previous(&mut self) {
        self.select(self.selected().saturating_sub(1));
    }

    /// Narrows the list to the fonts that hold these letters.
    pub fn set_filter(&mut self, text: &str) {
        self.filter = text.trim().to_owned();
        self.keep_in_view();
    }

    /// The highlight stays on its font while the list holds it, else goes to the
    /// first of the list.
    fn keep_in_view(&mut self) {
        let names = self.names();
        let held = self
            .name
            .as_deref()
            .is_some_and(|wanted| names.contains(&wanted));
        if !held {
            self.name = names.first().map(|name| (*name).to_owned());
        }
    }
}
