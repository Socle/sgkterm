// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The home page, which lists the servers. Its content and keyboard are those of
//! the core; this view draws them and passes on the keyboard and the mouse.

mod draw;

use gpui::{
    App, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Pixels, Point,
    ScrollHandle, Window,
};
use sgkterm_core::{
    browser::{Browser, BrowserAction, TileKind, Zone},
    dialog::TextField,
};

use crate::{
    actions::{Copy, Cut, Paste, SelectAll},
    keys,
    text_input::{TextInput, text_input},
};

/// What the screen tells whoever opened it.
pub enum InventoryEvent {
    /// The user chose what to do.
    Chosen(BrowserAction),
    /// The user chose, in the menu of *Connect with…*, how to open servers.
    OpenAs {
        /// The servers, as they are designated.
        servers: Vec<String>,
        /// The identity; empty for the settings as they are.
        identity: String,
    },
}

/// The home page on screen.
pub struct InventoryView {
    /// What is shown, and what is chosen.
    pub browser: Browser,
    /// What could not be applied when the application started.
    pub told: Vec<String>,
    /// Where the menu of a right click is open.
    menu: Option<Point<Pixels>>,
    /// Whether the list of *Connect with…* is open beside the menu.
    submenu: bool,
    /// What *Connect with…* lists, worked out when the menu opens.
    ways: Option<Vec<sgkterm_core::browser::OpenAsItem>>,
    focus: FocusHandle,
    /// Text being composed by the input method.
    composing: String,
    /// How many cards stand side by side, as last drawn.
    columns: usize,
    cards: ScrollHandle,
    tree: ScrollHandle,
    manage: ScrollHandle,
}

impl EventEmitter<InventoryEvent> for InventoryView {}

impl Focusable for InventoryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

text_input!(InventoryView);

impl TextInput for InventoryView {
    fn composing(&mut self) -> &mut String {
        &mut self.composing
    }

    fn composed(&self) -> &str {
        &self.composing
    }

    fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        // Typing over the folders or the list searches; a space presses.
        if matches!(self.browser.zone(), Zone::Tiles | Zone::Tree | Zone::List)
            && !text.trim().is_empty()
        {
            self.browser.focus(Zone::Search);
        }
        self.edit(|field| field.insert(text), cx);
    }
}

impl InventoryView {
    /// Shows the page.
    pub fn new(browser: Browser, cx: &mut Context<Self>) -> Self {
        Self {
            browser,
            told: Vec::new(),
            menu: None,
            submenu: false,
            ways: None,
            focus: cx.focus_handle(),
            composing: String::new(),
            columns: 1,
            cards: ScrollHandle::new(),
            tree: ScrollHandle::new(),
            manage: ScrollHandle::new(),
        }
    }

    /// Starts the page anew.
    pub fn show(&mut self, browser: Browser) {
        self.browser = browser;
        self.menu = None;
        self.composing.clear();
        self.cards = ScrollHandle::new();
        self.tree = ScrollHandle::new();
    }

    fn choose(&mut self, action: BrowserAction, cx: &mut Context<Self>) {
        self.menu = None;
        self.composing.clear();
        cx.emit(InventoryEvent::Chosen(action));
    }

    /// Applies an edit to the search.
    fn edit(&mut self, edit: impl FnOnce(&mut TextField), cx: &mut Context<Self>) {
        if let Some(field) = self.browser.search_mut() {
            edit(field);
            self.browser.searched();
            self.reveal();
            cx.notify();
        }
    }

    /// How many lines of cards each kind takes, in the order drawn.
    fn lines_of_tiles(&self) -> Vec<(usize, usize)> {
        let mut groups: Vec<(std::mem::Discriminant<TileKind>, usize)> = Vec::new();
        for tile in self.browser.tiles() {
            let kind = std::mem::discriminant(&tile.kind);
            match groups.last_mut() {
                Some((last, count)) if *last == kind => *count += 1,
                _ => groups.push((kind, 1)),
            }
        }
        groups
            .into_iter()
            .map(|(_, count)| (count, count.div_ceil(self.columns)))
            .collect()
    }

    /// Scrolls to the chosen folder, card or server.
    fn reveal(&self) {
        let scope = self.browser.scope();
        if let Some(rank) = self
            .browser
            .rows()
            .iter()
            .position(|row| row.scope == scope)
        {
            self.tree.scroll_to_item(rank);
        }
        // The cards scroll by heading and by line.
        let groups = self.lines_of_tiles();
        match self.browser.zone() {
            Zone::Tiles => {
                let (mut line, mut left) = (0, self.browser.tile_cursor());
                for (count, lines) in groups {
                    if left < count {
                        self.cards.scroll_to_item(line + 1 + left / self.columns);
                        break;
                    }
                    line += 1 + lines;
                    left -= count;
                }
            }
            Zone::Search | Zone::List => {
                if let Some(rank) = self.browser.cursor() {
                    let above: usize = groups.iter().map(|(_, lines)| 1 + lines).sum();
                    // The first line goes with what is above it.
                    let line = rank / self.columns;
                    self.cards
                        .scroll_to_item(if line == 0 { 0 } else { above + 1 + line });
                }
            }
            Zone::Tree => {}
            Zone::Button(rank) => {
                let first = self
                    .browser
                    .buttons
                    .iter()
                    .position(|button| button.action.manages());
                if let Some(below) = first.and_then(|first| rank.checked_sub(first)) {
                    self.manage.scroll_to_item(below);
                }
            }
        }
    }

    /// Handles the keys that move around and edit. The others are left to the
    /// input method, which types them.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            return;
        }
        let keystroke = &event.keystroke;
        let command = keystroke.modifiers.platform || keystroke.modifiers.control;
        let on_button = matches!(self.browser.zone(), Zone::Button(_));
        let on_card = self.browser.zone() == Zone::Tiles;
        // An open menu takes the next key only to close.
        let closed = self.menu.take().is_some();
        // Nor does a key act on what a right click was on.
        self.browser.close_menu();
        if closed && keystroke.key == "escape" {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match keystroke.key.as_str() {
            "tab" if !command => {
                if keystroke.modifiers.shift {
                    self.browser.previous();
                } else {
                    self.browser.next();
                }
            }
            "enter" => {
                if let Some(action) = self.browser.submit() {
                    self.choose(action, cx);
                }
            }
            "space" if self.browser.zone() == Zone::List => self.browser.mark(),
            "a" if command && self.browser.zone() == Zone::List => self.browser.mark_all(),
            "space" if on_button => {
                if let Some(action) = self.browser.submit() {
                    self.choose(action, cx);
                }
            }
            // Escape first lets go of the selection.
            "escape" => {
                if !self.browser.clear_marks() {
                    self.choose(BrowserAction::Close, cx);
                }
            }
            "up" => self.browser.up(),
            "down" => self.browser.down(),
            // In the folders, as in a file manager: left hides the folders
            // of the one shown, right shows them.
            "left" if self.browser.zone() == Zone::Tree => {
                self.browser.collapse_shown();
            }
            "right" if self.browser.zone() == Zone::Tree => {
                self.browser.expand_shown();
            }
            "left" if on_button => self.browser.previous(),
            "right" if on_button => self.browser.next(),
            "left" if on_card => self.browser.up(),
            "right" if on_card => self.browser.down(),
            "left" if self.browser.zone() == Zone::List => self.browser.across(false),
            "right" if self.browser.zone() == Zone::List => self.browser.across(true),
            _ => {
                let Some(edit) = keys::field_edit(keystroke) else {
                    return;
                };
                if let Some(field) = self.browser.search_mut()
                    && field.apply(edit)
                {
                    self.browser.searched();
                }
            }
        }
        self.reveal();
        cx.stop_propagation();
        cx.notify();
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.browser.search.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        let mut taken = None;
        self.edit(|field| taken = field.cut(), cx);
        if let Some(text) = taken {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(field) = self.browser.search_mut() {
            field.select_all();
            cx.notify();
        }
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            // A copied line usually ends with its line break.
            let text = text.trim_end_matches(['\r', '\n']);
            self.edit(|field| field.insert(text), cx);
        }
    }
}
