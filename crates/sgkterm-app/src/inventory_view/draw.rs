// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The drawing of the home page: the folders along its left, the cards in the
//! middle and the chosen server described on the right.

use gpui::{
    AnyElement, Context, ElementInputHandler, Focusable, FontWeight, MouseButton, MouseDownEvent,
    Pixels, Point, SharedString, Stateful, Window, anchored, canvas, deferred, div, prelude::*, px,
};
use sgkterm_core::{
    browser::{BrowserAction, Fold, Line, Scope, Sheet, Tile, TileKind, Zone},
    i18n::{Language, Text},
    inventory::{Alert, AlertColour, Group},
    theme::{Rgb, Theme, alert_colours, tag_colour},
};

use super::{InventoryEvent, InventoryView};
use crate::{
    Preferences, appearance,
    field_line::{FieldLine, Pointer},
    icons::{self, Icon},
};

/// The width of the folders.
const SIDEBAR: f32 = 232.0;
/// The same in a small window.
const NARROW_SIDEBAR: f32 = 152.0;
/// The width of the description of the chosen server.
const SHEET: f32 = 320.0;
/// The width of the window from which it shows.
const SHEET_FROM: f32 = 1180.0;
/// The width of the middle under which the buttons beside the search show their
/// icons alone.
const NAMED_FROM: f32 = 660.0;
/// The narrowest a card is.
const CARD: f32 = 224.0;
/// The room between two cards.
const GAP: f32 = 8.0;

/// What a card looks like at a time.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    /// Chosen, or among those acted on together.
    Chosen,
    /// Where the keyboard is, which is not by itself a choice.
    Pointed,
}

/// The group a row of the folders stands for, when it is a folder.
fn folder_group(scope: Scope) -> Option<Group> {
    match scope {
        Scope::Folder(folder) => Some(Group::Folder(folder)),
        Scope::All | Scope::View(_) => None,
    }
}

/// The colours of the square of a card, and of the icon on it.
fn square_colours(warning: Option<AlertColour>, theme: Theme) -> (Rgb, Rgb) {
    warning
        .and_then(alert_colours)
        .unwrap_or((theme.accent(), theme.background))
}

/// A square holding an icon, in the warning colour of what it stands for.
fn square(drawing: Icon, side: f32, warning: Option<AlertColour>, theme: Theme) -> gpui::Div {
    let (behind, ink) = square_colours(warning, theme);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded_lg()
        .bg(appearance::colour(behind))
        .child(icons::icon(drawing, side * 0.55, ink))
}

/// What a card says, and how it looks.
struct Face {
    title: String,
    detail: String,
    chip: Option<gpui::Div>,
    look: Look,
}

/// A card: a square, a name and a few words.
fn card(
    id: (&'static str, usize),
    mark: gpui::Div,
    face: Face,
    compact: bool,
    theme: Theme,
) -> Stateful<gpui::Div> {
    let Face {
        title,
        detail,
        chip,
        look,
    } = face;
    let hover = appearance::colour(theme.selection);
    div()
        .id(id)
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap_2p5()
        .px_2()
        .h(px(if compact { 40.0 } else { 56.0 }))
        .rounded_xl()
        .border_1()
        .border_color(appearance::colour(match look {
            Look::Plain => theme.border(),
            Look::Chosen => theme.accent(),
            Look::Pointed => theme.focus_ring(),
        }))
        .bg(appearance::colour(theme.chrome))
        .when(look == Look::Chosen, |card| card.bg(hover))
        // Fainter than what the keyboard chose: one card looks chosen at a time.
        .when(look == Look::Plain, |card| {
            card.hover(|style| style.border_color(appearance::colour(theme.muted())))
        })
        .child(mark)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .min_w_0()
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(SharedString::from(title)),
                        )
                        .children(chip),
                )
                .children((!compact && !detail.is_empty()).then(|| {
                    div()
                        .truncate()
                        .text_size(px(11.0))
                        .text_color(appearance::colour(theme.muted()))
                        .child(SharedString::from(detail))
                })),
        )
}

/// A line of cards, each as wide as those of the other lines.
fn row(cards: Vec<AnyElement>, columns: usize) -> AnyElement {
    // The line is shared among cells without padding or border: what a card has
    // of either would otherwise widen it beside an empty place.
    let mut cards = cards.into_iter();
    let cells: Vec<_> = (0..columns)
        .map(|_| div().flex().flex_1().min_w_0().children(cards.next()))
        .collect();
    div()
        .flex()
        .flex_none()
        .gap(px(GAP))
        .pb(px(GAP))
        .children(cells)
        .into_any_element()
}

fn heading(words: String, theme: Theme) -> AnyElement {
    div()
        .flex_none()
        .pt_1()
        .pb_1p5()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(appearance::colour(theme.muted()))
        .child(SharedString::from(words))
        .into_any_element()
}

/// A tag, or a word set apart as one.
fn tag(words: String, theme: Theme) -> gpui::Div {
    div()
        .flex_none()
        .max_w_full()
        .truncate()
        .px_2()
        .rounded_full()
        .border_1()
        .border_color(appearance::colour(theme.border()))
        .text_size(px(11.0))
        .text_color(appearance::colour(theme.muted()))
        .child(SharedString::from(words))
}

/// How a button of the page is drawn.
#[derive(Clone, Copy)]
enum Style {
    /// The one thing most often done.
    Main,
    /// Beside the search, with an icon.
    Top(Icon),
    /// Any other.
    Plain,
    /// One of the many along the folders.
    Quiet,
}

impl InventoryView {
    /// A button of the page, by its rank.
    fn button(
        &self,
        rank: usize,
        style: Style,
        compact: bool,
        focused: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let button = self.browser.buttons.get(rank)?;
        let action = button.action;
        let label = SharedString::from(button.label.clone());
        let pointed = focused && self.browser.zone() == Zone::Button(rank);
        let hover = appearance::colour(theme.selection);
        let ring = appearance::colour(theme.focus_ring());
        let drawn = div()
            .id(("home-button", rank))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap_1p5()
            .rounded_lg()
            .border_2()
            .on_click(cx.listener(move |view, _, _, cx| {
                // A button acts on what is shown, not on an old right click.
                view.browser.close_menu();
                view.choose(action, cx);
            }));
        Some(match style {
            Style::Main => drawn
                .h(px(34.0))
                .bg(appearance::colour(theme.accent()))
                .border_color(if pointed {
                    ring
                } else {
                    appearance::colour(theme.accent())
                })
                .text_color(appearance::colour(theme.background))
                .font_weight(FontWeight::MEDIUM)
                .child(label),
            Style::Top(drawing) => drawn
                .h(px(32.0))
                .px_2p5()
                .bg(appearance::colour(theme.chrome))
                .border_color(if pointed {
                    ring
                } else {
                    appearance::colour(theme.chrome)
                })
                .hover(|style| style.bg(hover))
                .child(icons::icon(drawing, 16.0, theme.accent()))
                // In a small window, the icon names it, with a tip.
                .map(|button| {
                    if compact {
                        button.tooltip(icons::tip(label.to_string()))
                    } else {
                        button.child(label.clone())
                    }
                }),
            Style::Plain => drawn
                .px_2()
                .py_0p5()
                .text_size(px(12.0))
                .bg(appearance::colour(theme.chrome))
                .border_color(if pointed {
                    ring
                } else {
                    appearance::colour(theme.chrome)
                })
                .hover(|style| style.bg(hover))
                .child(label),
            Style::Quiet => drawn
                .justify_start()
                .px_2()
                .text_size(px(12.0))
                .text_color(appearance::colour(theme.muted()))
                .border_color(if pointed {
                    ring
                } else {
                    appearance::colour(theme.background)
                })
                .hover(|style| style.bg(hover))
                .child(label),
        })
    }

    /// The ranks of the buttons a test chooses.
    fn ranks(&self, wanted: impl Fn(BrowserAction) -> bool) -> Vec<usize> {
        self.browser
            .buttons
            .iter()
            .enumerate()
            .filter(|(_, button)| wanted(button.action))
            .map(|(rank, _)| rank)
            .collect()
    }

    /// The folders and views along the left, with what manages them.
    fn sidebar(
        &self,
        compact: bool,
        focused: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = appearance::colour(theme.selection);
        let scope = self.browser.scope();
        let pointed = focused && self.browser.zone() == Zone::Tree;
        let rows: Vec<_> = self
            .browser
            .rows()
            .iter()
            .enumerate()
            .map(|(rank, row)| {
                let shown = row.scope == scope;
                div()
                    .id(("folder", rank))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .pl(px(8.0 + 14.0 * row.depth as f32))
                    .pr_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(appearance::colour(if shown && pointed {
                        theme.focus_ring()
                    } else {
                        theme.background
                    }))
                    .when(shown, |line| line.bg(hover))
                    // What a right click is on is outlined, like a server.
                    .when(
                        folder_group(row.scope)
                            .is_some_and(|group| self.browser.pointed() == Some(&group)),
                        |line| line.border_color(appearance::colour(theme.focus_ring())),
                    )
                    .hover(|style| style.bg(appearance::colour(theme.chrome)))
                    // The mark that shows or hides the folders of a folder
                    // takes the room of a folder that has none, so that the
                    // names line up.
                    .children(matches!(row.scope, Scope::Folder(_)).then(|| {
                        let slot = div()
                            .id(("fold", rank))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(px(14.0))
                            .h(px(14.0))
                            .ml(px(-4.0));
                        match row.fold {
                            Fold::Leaf => slot,
                            Fold::Open | Fold::Closed => slot
                                .rounded_sm()
                                .hover(|style| style.bg(appearance::colour(theme.selection)))
                                .child(icons::icon(
                                    if row.fold == Fold::Open {
                                        Icon::Down
                                    } else {
                                        Icon::Next
                                    },
                                    12.0,
                                    theme.muted(),
                                ))
                                // Only this changes: the row is not chosen.
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |view, _, window, cx| {
                                        view.browser.toggle_row(rank);
                                        window.focus(&view.focus, cx);
                                        cx.stop_propagation();
                                        cx.notify();
                                    }),
                                ),
                        }
                    }))
                    .children(
                        matches!(row.scope, Scope::Folder(_))
                            .then(|| icons::icon(Icon::Folder, 14.0, theme.muted())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(match row.scope {
                                // A view is no folder: it is marked apart.
                                Scope::View(_) => format!("◇ {}", row.label),
                                Scope::All | Scope::Folder(_) => row.label.clone(),
                            })),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(11.0))
                            .text_color(appearance::colour(theme.muted()))
                            .child(SharedString::from(row.count.to_string())),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, _, window, cx| {
                            view.browser.select_row(rank);
                            window.focus(&view.focus, cx);
                            cx.notify();
                        }),
                    )
                    .when_some(folder_group(row.scope), |line, group| {
                        line.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                                // As on a server, the click chooses first.
                                view.browser.select_row(rank);
                                view.offer_all(group.clone(), event.position, window, cx);
                            }),
                        )
                    })
            })
            .collect();
        let manage: Vec<_> = self
            .ranks(BrowserAction::manages)
            .into_iter()
            .filter_map(|rank| self.button(rank, Style::Quiet, compact, focused, theme, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .min_h_0()
            .w(px(if compact { NARROW_SIDEBAR } else { SIDEBAR }))
            .border_r_1()
            .border_color(appearance::colour(theme.border()))
            .child(
                div()
                    .id("folders")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .p_2()
                    .overflow_y_scroll()
                    .track_scroll(&self.tree)
                    .children(rows),
            )
            .child(
                div()
                    .id("manage")
                    .flex()
                    .flex_col()
                    .flex_none()
                    .max_h(gpui::relative(0.45))
                    .p_2()
                    .border_t_1()
                    .border_color(appearance::colour(theme.border()))
                    .overflow_y_scroll()
                    .track_scroll(&self.manage)
                    .children(manage),
            )
            .into_any_element()
    }

    /// The cards of the folders, destinations and workspaces, kind by kind.
    fn tile_lines(
        &self,
        compact: bool,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // Chosen with the mouse or the keyboard, the card stays so while the
        // choice is not back on the servers.
        let pointed = (self.browser.zone() == Zone::Tiles).then(|| self.browser.tile_cursor());
        let tiles = self.browser.tiles();
        let mut drawn = Vec::new();
        let mut rank = 0;
        for (count, _) in self.lines_of_tiles() {
            let Some(first) = tiles.get(rank) else { break };
            let kind = match first.kind {
                TileKind::Folder(_) => Text::HomeFolders,
                TileKind::Recent(_) => Text::HomeRecent,
                TileKind::Workspace(_) => Text::HomeWorkspaces,
            };
            drawn.push(heading(language.text(kind).to_owned(), theme));
            let cards: Vec<_> = tiles[rank..rank + count]
                .iter()
                .enumerate()
                .map(|(at, tile)| {
                    let rank = rank + at;
                    // A right click on a folder moves the outline onto it.
                    let outlined = match self.browser.pointed() {
                        Some(Group::Folder(held)) => tile.kind == TileKind::Folder(*held),
                        _ => pointed == Some(rank),
                    };
                    let held = !self.browser.server_chosen() && outlined;
                    Self::tile(rank, tile, outlined, held, compact, theme, cx)
                })
                .collect();
            let mut cards = cards.into_iter().peekable();
            while cards.peek().is_some() {
                let line = cards.by_ref().take(self.columns).collect();
                drawn.push(row(line, self.columns));
            }
            rank += count;
        }
        drawn
    }

    fn tile(
        rank: usize,
        tile: &Tile,
        pointed: bool,
        held: bool,
        compact: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawing = match tile.kind {
            TileKind::Folder(_) => Icon::Folder,
            TileKind::Recent(_) => Icon::Server,
            TileKind::Workspace(_) => Icon::Workspace,
        };
        let side = if compact { 26.0 } else { 36.0 };
        card(
            ("card", rank),
            square(drawing, side, tile.colour, theme),
            Face {
                title: tile.title.clone(),
                detail: tile.detail.clone(),
                chip: None,
                look: if held {
                    Look::Chosen
                } else if pointed {
                    Look::Pointed
                } else {
                    Look::Plain
                },
            },
            compact,
            theme,
        )
        .on_click(cx.listener(move |view, _, window, cx| {
            window.focus(&view.focus, cx);
            if let Some(action) = view.browser.click_tile(rank) {
                view.choose(action, cx);
            }
            view.reveal();
            cx.notify();
        }))
        .when_some(
            match tile.kind {
                TileKind::Folder(folder) => Some(Group::Folder(folder)),
                TileKind::Recent(_) | TileKind::Workspace(_) => None,
            },
            |card, group| {
                card.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                        view.browser.choose_tile(rank);
                        view.offer_all(group.clone(), event.position, window, cx);
                    }),
                )
            },
        )
        .into_any_element()
    }

    /// The cards of the servers, line by line.
    fn server_lines(
        &self,
        compact: bool,
        focused: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let listed = self.browser.listed();
        let chosen = self.browser.cursor();
        // With a selection, it alone is painted as such; the card the keyboard
        // is on is only outlined.
        let selecting = listed.iter().any(|line| line.marked);
        let on_servers = self.browser.server_chosen();
        let pointed = focused && self.browser.zone() == Zone::List;
        let side = if compact { 26.0 } else { 36.0 };
        let mut cards = listed.into_iter().enumerate().map(|(rank, line)| {
            let Line {
                name,
                detail,
                alert,
                marked,
            } = line;
            let look = if marked || (on_servers && !selecting && chosen == Some(rank)) {
                Look::Chosen
            } else if pointed && chosen == Some(rank) {
                Look::Pointed
            } else {
                Look::Plain
            };
            let warning = alert.as_ref().map(|alert| alert.colour);
            let chip = alert.and_then(|alert: Alert| appearance::chip(&alert, cx));
            card(
                ("server", rank),
                square(Icon::Server, side, warning, theme),
                Face {
                    title: name,
                    detail,
                    chip,
                    look,
                },
                compact,
                theme,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let modifiers = event.modifiers;
                    let marking = modifiers.platform || modifiers.control;
                    if modifiers.shift {
                        view.browser.mark_to(rank);
                    } else if marking {
                        view.browser.mark_line(rank);
                    } else {
                        view.browser.click_line(rank);
                    }
                    window.focus(&view.focus, cx);
                    cx.notify();
                    // A second click opens the server.
                    if event.click_count == 2 && !marking && !modifiers.shift {
                        view.choose(BrowserAction::Connect, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.browser.open_menu(rank);
                    view.menu = Some(event.position);
                    view.submenu = false;
                    view.ways = view.browser.open_as_menu();
                    window.focus(&view.focus, cx);
                    cx.notify();
                }),
            )
            .into_any_element()
        });
        let mut lines = Vec::new();
        loop {
            let line: Vec<_> = cards.by_ref().take(self.columns).collect();
            if line.is_empty() {
                return lines;
            }
            lines.push(row(line, self.columns));
        }
    }

    /// The way from every server to what is shown, each step leading back.
    fn path(&self, focused: bool, theme: Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let path = self.browser.path();
        if path.len() < 2 {
            return None;
        }
        let last = path.len() - 1;
        let hover = appearance::colour(theme.selection);
        let steps = path.into_iter().enumerate().map(|(step, (rank, name))| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .children((step > 0).then(|| icons::icon(Icon::Next, 14.0, theme.muted())))
                .child(
                    div()
                        .id(("step", step))
                        .px_1()
                        .rounded_sm()
                        .map(|name| {
                            if step == last {
                                name.font_weight(FontWeight::MEDIUM)
                            } else {
                                name.text_color(appearance::colour(theme.accent()))
                                    .hover(|style| style.bg(hover))
                            }
                        })
                        .child(SharedString::from(name))
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.browser.select_row(rank);
                            view.browser.focus(Zone::List);
                            window.focus(&view.focus, cx);
                            cx.notify();
                        })),
                )
        });
        let steps: Vec<_> = steps.collect();
        let all = self
            .ranks(|action| action == BrowserAction::OpenAll)
            .first()
            .and_then(|&rank| self.button(rank, Style::Plain, false, focused, theme, cx));
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap_1()
                .children(steps)
                .child(div().flex_1())
                .children(all)
                .into_any_element(),
        )
    }

    /// The chosen server described on the right, with what can be done to it.
    fn sheet(
        &self,
        sheet: Option<Sheet>,
        focused: bool,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let muted = appearance::colour(theme.muted());
        let border = appearance::colour(theme.border());
        let find = |action| self.ranks(|a| a == action).first().copied();
        let mut drawn = |action, style| {
            find(action).and_then(|rank| self.button(rank, style, false, focused, theme, cx))
        };
        let main = drawn(BrowserAction::Connect, Style::Main);
        let beside: Vec<_> = [
            BrowserAction::Beside,
            BrowserAction::Diagnose,
            BrowserAction::EditServer,
            BrowserAction::OpenAs,
        ]
        .into_iter()
        .filter_map(|action| drawn(action, Style::Plain).map(|button| button.flex_1()))
        .collect();
        let others: Vec<_> = [
            BrowserAction::CopyServer,
            BrowserAction::Move,
            BrowserAction::Tags,
            BrowserAction::Delete,
            BrowserAction::SelectAll,
        ]
        .into_iter()
        .filter_map(|action| drawn(action, Style::Plain))
        .collect();
        let panel = div()
            .id("sheet")
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .min_h_0()
            .w(px(SHEET))
            .gap_3()
            .p_4()
            .border_l_1()
            .border_color(border)
            .overflow_y_scroll();
        let Some(sheet) = sheet else {
            // Several servers, or none: what acts on them stands alone.
            return panel
                .children(main)
                .child(div().flex().flex_wrap().gap_1().children(beside))
                .child(div().flex().flex_wrap().gap_1().children(others))
                .into_any_element();
        };
        let warning = sheet.alert.as_ref().map(|alert| alert.colour);
        let chip = sheet
            .alert
            .as_ref()
            .and_then(|alert| appearance::chip(alert, cx));
        let address = (sheet.address != sheet.name).then(|| {
            div()
                .text_size(px(12.0))
                .text_color(muted)
                .child(SharedString::from(sheet.address.clone()))
        });
        let hover = appearance::colour(theme.selection);
        let tags: Vec<_> = sheet
            .tags
            .iter()
            .enumerate()
            .map(|(rank, held)| {
                let group = Group::Tag(held.name.clone());
                let colour = tag_colour(held.origin).map(appearance::colour);
                tag(held.name.clone(), theme)
                    .when_some(colour, |tag, colour| {
                        tag.border_color(colour).text_color(colour)
                    })
                    .id(("sheet-tag", rank))
                    .tooltip(icons::tip(
                        cx.global::<Preferences>()
                            .language
                            .text(held.origin.text())
                            .to_owned(),
                    ))
                    .hover(|style| style.bg(hover))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener({
                            let group = group.clone();
                            move |view, event: &MouseDownEvent, window, cx| {
                                view.offer_all(group.clone(), event.position, window, cx);
                            }
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                            view.offer_all(group.clone(), event.position, window, cx);
                        }),
                    )
            })
            .collect();
        let settings = sheet.settings.into_iter().map(|line| {
            div()
                .flex()
                .flex_none()
                .items_start()
                .justify_between()
                .gap_3()
                .py_1p5()
                .border_b_1()
                .border_color(border)
                .text_size(px(12.0))
                .child(
                    div()
                        .flex_none()
                        .text_color(muted)
                        .child(SharedString::from(line.label)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .min_w_0()
                        .child(div().text_right().child(SharedString::from(line.value)))
                        // Where it comes from is said only when something set it.
                        .children((!line.usual).then(|| {
                            div()
                                .text_size(px(11.0))
                                .text_color(appearance::colour(theme.accent()))
                                .child(SharedString::from(line.origin))
                        })),
                )
        });
        panel
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .child(square(Icon::Server, 44.0, warning, theme))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(SharedString::from(sheet.name.clone())),
                            )
                            .children(address),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap_1()
                    .children(chip)
                    .children(tags),
            )
            .children(sheet.problem.map(|problem| {
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(appearance::colour(theme.ansi[1]))
                    .child(SharedString::from(problem))
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_1p5()
                    .children(main)
                    .child(div().flex().flex_wrap().gap_1().children(beside)),
            )
            .child(div().flex().flex_col().flex_none().children(settings))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .gap_1()
                    .children(others),
            )
            .into_any_element()
    }

    /// Offers to open every server of a folder or a tag, where the pointer is.
    fn offer_all(
        &mut self,
        group: Group,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.browser.open_group_menu(group);
        self.menu = Some(position);
        self.submenu = false;
        self.ways = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The menu of a right click.
    fn draw_menu(
        &self,
        position: Point<Pixels>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hover = appearance::colour(theme.selection);
        // *Connect with…* lists its choices beside the menu, when they are few.
        let ways = self.ways.clone();
        let has_ways = ways.is_some();
        let listed = self.submenu && has_ways;
        // Every line has the same height, so that the list opens level with the
        // line that opens it; what removes stands apart, with a space above.
        const LINE: f32 = 28.0;
        const GAP: f32 = 4.0;
        let menu = self.browser.menu();
        let apart = |rank: usize, action: BrowserAction| {
            matches!(action, BrowserAction::Delete | BrowserAction::DeleteFolder)
                || (action == BrowserAction::NewFolder && rank > 0)
        };
        let above: f32 = menu
            .iter()
            .enumerate()
            .take_while(|(_, button)| button.action != BrowserAction::OpenAs)
            .map(|(rank, button)| LINE + if apart(rank, button.action) { GAP } else { 0.0 })
            .sum();
        let entries = menu.into_iter().enumerate().map(|(rank, button)| {
            let action = button.action;
            let opens_list = action == BrowserAction::OpenAs && has_ways;
            div()
                .id(("server-menu", rank))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .h(px(LINE))
                .when(opens_list && listed, |item| item.bg(hover))
                .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                    if *hovered && view.submenu != opens_list {
                        view.submenu = opens_list;
                        cx.notify();
                    }
                }))
                .px_3()
                .rounded_sm()
                // What removes stands apart from the rest, and what manages
                // a folder from what opens it.
                .when(apart(rank, action), |item| {
                    item.mt_1()
                        .border_t_1()
                        .border_color(appearance::colour(theme.border()))
                })
                .hover(|style| style.bg(hover))
                .child(SharedString::from(button.label))
                .when(opens_list, |item| item.child("›"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if opens_list {
                        view.submenu = true;
                        cx.notify();
                    } else {
                        view.choose(action, cx);
                    }
                }))
        });
        let servers = if listed {
            self.browser.open_as_servers()
        } else {
            Vec::new()
        };
        let submenu = ways.filter(|_| listed).map(|ways| {
            div()
                .id("server-submenu")
                .flex()
                .flex_col()
                .mt(px(above))
                .p_1()
                .min_w(px(180.0))
                .rounded_md()
                .border_1()
                .border_color(appearance::colour(theme.border()))
                .bg(appearance::colour(theme.background))
                .shadow_lg()
                .children(ways.into_iter().enumerate().map(|(rank, way)| {
                    let servers = servers.clone();
                    let identity = way.identity.clone();
                    div()
                        .id(("server-submenu", rank))
                        .flex()
                        .items_center()
                        .h(px(LINE))
                        .px_3()
                        .rounded_sm()
                        .hover(|style| style.bg(hover))
                        .child(SharedString::from(way.label))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.menu = None;
                            view.submenu = false;
                            cx.emit(InventoryEvent::OpenAs {
                                servers: servers.clone(),
                                identity: identity.clone(),
                            });
                            cx.notify();
                        }))
                }))
        });
        deferred(
            anchored().position(position).snap_to_window().child(
                div()
                    .id("server-menu")
                    .occlude()
                    .flex()
                    .items_start()
                    .gap_1()
                    .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                        view.menu = None;
                        view.submenu = false;
                        view.browser.close_menu();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .p_1()
                            .min_w(px(180.0))
                            .rounded_md()
                            .border_1()
                            .border_color(appearance::colour(theme.border()))
                            .bg(appearance::colour(theme.background))
                            .shadow_lg()
                            .children(entries),
                    )
                    .children(submenu),
            ),
        )
        .into_any_element()
    }
}

impl Render for InventoryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let chrome = appearance::colour(theme.chrome);
        let ring = appearance::colour(theme.focus_ring());
        let muted = appearance::colour(theme.muted());
        let danger = appearance::colour(theme.ansi[1]);
        let selection = appearance::colour(theme.selection);
        let focused = self.focus.is_focused(window);
        let zone = self.browser.zone();
        let language = cx.global::<Preferences>().language;
        // A small window keeps its room for the folders and the cards.
        let size = window.viewport_size();
        let compact = size.height < px(560.0) || size.width < px(720.0);
        let described = !compact && size.width >= px(SHEET_FROM);
        let middle = f32::from(size.width)
            - if compact { NARROW_SIDEBAR } else { SIDEBAR }
            - if described { SHEET } else { 0.0 }
            - 24.0;
        // Whole cards only: truncation is the intent.
        self.columns = (((middle + GAP) / (CARD + GAP)) as usize).max(1);
        self.browser.set_columns(self.columns);

        let searching = focused && zone == Zone::Search;
        let composing = if searching {
            self.composing.as_str()
        } else {
            ""
        };
        let (shown, cursor) = self.browser.search.shown(composing);
        let line = FieldLine {
            id: ("search-line", 0),
            text: shown,
            placeholder: Some(language.text(Text::HomeSearch).into()),
            cursor,
            active: searching,
            selected: self
                .browser
                .search
                .shown_selection()
                .filter(|_| composing.is_empty()),
            onwards: false,
            among: false,
            clickable: composing.is_empty(),
            padding: px(10.0),
            cursor_height: px(18.0),
            selection,
        }
        .draw(cx.listener(|view, pointer: &Pointer, window, cx| {
            view.browser.focus(Zone::Search);
            window.focus(&view.focus, cx);
            pointer.act_on(&mut view.browser.search, cx);
            cx.notify();
        }))
        .size_full();
        let search = div()
            .id("search")
            .flex_1()
            // Narrower, the buttons go to the next line.
            .min_w(px(220.0))
            .h(px(32.0))
            .rounded_lg()
            .border_1()
            .border_color(if searching { ring } else { chrome })
            .bg(chrome)
            .child(line)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, window, cx| {
                    view.browser.focus(Zone::Search);
                    window.focus(&view.focus, cx);
                    cx.notify();
                }),
            );
        let beside: Vec<_> = self
            .ranks(BrowserAction::tops)
            .into_iter()
            .filter_map(|rank| {
                let drawing = match self.browser.buttons.get(rank)?.action {
                    BrowserAction::LocalTerminal => Icon::Terminal,
                    BrowserAction::QuickConnect => Icon::Typed,
                    _ => Icon::New,
                };
                // The search keeps its room: names give way to icons.
                let narrow = compact || middle < NAMED_FROM;
                self.button(rank, Style::Top(drawing), narrow, focused, theme, cx)
            })
            .collect();
        let typed = self.browser.typed().map(|typed| {
            div()
                .id("typed")
                .flex_none()
                .px_3()
                .py_1p5()
                .rounded_lg()
                .bg(selection)
                .child(SharedString::from(language.connect_to(typed)))
                .on_click(cx.listener(|view, _, _, cx| view.choose(BrowserAction::Connect, cx)))
        });
        let status = self
            .browser
            .status
            .iter()
            // The last line is what changed last: the selection.
            .skip(if compact {
                self.browser.status.len().saturating_sub(1)
            } else {
                0
            })
            .map(|line| {
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(muted)
                    .child(SharedString::from(line.clone()))
            });
        let problems = self
            .told
            .iter()
            .cloned()
            .chain(self.browser.error.clone())
            .map(|problem| {
                div()
                    .flex_none()
                    .text_color(danger)
                    .child(SharedString::from(problem))
            });
        // The cards scroll together: each heading and each line is one of what
        // is scrolled to.
        let mut cards = self.tile_lines(compact, theme, language, cx);
        cards.push(heading(language.text(Text::HomeServers).to_owned(), theme));
        cards.extend(self.server_lines(compact, focused, theme, cx));
        cards.extend(self.browser.more(language).map(|more| {
            div()
                .flex_none()
                .text_color(muted)
                .child(SharedString::from(more))
                .into_any_element()
        }));
        // Without room for the description, what acts on servers goes below.
        let below: Vec<_> = if described {
            Vec::new()
        } else {
            self.ranks(|action| {
                !action.tops() && !action.manages() && action != BrowserAction::OpenAll
            })
            .into_iter()
            .filter_map(|rank| self.button(rank, Style::Plain, compact, focused, theme, cx))
            .collect()
        };
        let sheet = described.then(|| {
            // Several servers acted on together are not described as one.
            let one = self.browser.acted_on().len() < 2;
            let sheet = self.browser.sheet().filter(|_| one);
            self.sheet(sheet, focused, theme, cx)
        });
        let sidebar = self.sidebar(compact, focused, theme, cx);
        let menu = self
            .menu
            .map(|position| self.draw_menu(position, theme, cx));

        // Receives the text of the input method while the screen has the focus.
        let input = {
            let view = cx.entity();
            let focus = self.focus_handle(cx);
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
                },
            )
            .absolute()
            .size_full()
        };

        let middle = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_2()
            .p_3()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(search)
                    .children(beside),
            )
            .children(typed)
            .children(problems)
            .children(status)
            .children(self.path(focused, theme, cx))
            .child(
                div()
                    .id("cards")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.cards)
                    .children(cards),
            )
            .children((!below.is_empty()).then(|| {
                div()
                    .id("below")
                    .flex()
                    .flex_none()
                    .flex_wrap()
                    .justify_end()
                    .gap_1()
                    .max_h(px(60.0))
                    .overflow_y_scroll()
                    .children(below)
            }));

        div()
            .relative()
            .size_full()
            .flex()
            .bg(appearance::colour(theme.background))
            .text_color(text)
            .text_size(px(13.0))
            .track_focus(&self.focus_handle(cx))
            .key_context("Dialog")
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::select_all))
            .child(input)
            .child(sidebar)
            .child(middle)
            .children(sheet)
            .children(menu)
    }
}
