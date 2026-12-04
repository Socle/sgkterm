// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The line of a text field. It shapes its text itself, so that a click can be
//! traced back to the character under it.

use std::{ops::Range, rc::Rc};

use gpui::{
    App, Bounds, ContentMask, CursorStyle, DispatchPhase, HitboxBehavior, Hsla, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ShapedLine,
    SharedString, Styled, TextAlign, Window, canvas, fill, point, px, size,
};
use sgkterm_core::dialog::TextField;

use crate::text_menu;

/// Width of the cursor.
const CURSOR: Pixels = px(1.5);

/// What a field shows.
pub struct FieldLine {
    /// Tells this line from the others, to remember how far it is scrolled.
    pub id: (&'static str, usize),
    /// The text drawn, with what is being composed.
    pub text: String,
    /// Said where there is no text.
    pub placeholder: Option<SharedString>,
    /// Where the cursor is in the text, in bytes.
    pub cursor: usize,
    /// Whether the field has the keyboard.
    pub active: bool,
    /// The bytes of the text that are selected.
    pub selected: Option<Range<usize>>,
    /// Whether the selection goes on to the next line.
    pub onwards: bool,
    /// Whether it is one line among others, which a selection crosses.
    pub among: bool,
    /// Whether the pointer acts on it: not while text is being composed.
    pub clickable: bool,
    /// Room left on both sides of the text, which clicks reach too.
    pub padding: Pixels,
    /// Height of the cursor.
    pub cursor_height: Pixels,
    /// What is behind selected text.
    pub selection: Hsla,
}

/// What the pointer does on a line, at a byte of its text.
pub enum Pointer {
    /// The main button goes down, for the first, second or third time, with
    /// Shift held or not.
    Press {
        at: usize,
        clicks: usize,
        extend: bool,
    },
    /// It moves while held.
    Drag { at: usize },
    /// The other button goes down, there on the screen.
    Menu { at: usize, position: Point<Pixels> },
}

impl Pointer {
    /// Does it to a field of one line.
    pub fn act_on(&self, field: &mut TextField, cx: &mut App) {
        match *self {
            Self::Press { at, clicks, extend } => field.press(at, clicks, extend),
            Self::Drag { at } => field.drag(at),
            Self::Menu { at, position } => {
                // A click outside the selection moves the cursor there first.
                let held = field.shown_selection();
                if !held.is_some_and(|range| range.contains(&at)) {
                    field.press(at, 1, false);
                }
                text_menu::open(position, field.menu_state(), cx);
            }
        }
    }
}

/// What is remembered of a line from one drawing to the next.
#[derive(Default)]
struct Kept {
    /// How far its text is scrolled.
    offset: Pixels,
    /// Whether a selection started here and still follows the pointer.
    held: bool,
}

impl FieldLine {
    /// Draws the line, to be sized by the caller. `pointed` is told what the
    /// pointer does there.
    pub fn draw(
        self,
        pointed: impl Fn(&Pointer, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement + Styled {
        let Self {
            id,
            text,
            placeholder,
            cursor,
            active,
            selected,
            onwards,
            among,
            clickable,
            padding,
            cursor_height,
            selection,
        } = self;
        canvas(
            move |bounds, window, cx| {
                let style = window.text_style();
                let font_size = style.font_size.to_pixels(window.rem_size());
                let shape = |text: SharedString, colour: Hsla, window: &Window| {
                    let mut run = style.to_run(text.len());
                    run.color = colour;
                    window
                        .text_system()
                        .shape_line(text, font_size, &[run], None)
                };
                let placeholder = placeholder
                    .filter(|_| text.is_empty())
                    .map(|text| shape(text, style.color.opacity(0.5), window));
                let line = shape(text.into(), style.color, window);

                // A text longer than its field scrolls just enough for the
                // cursor to stay in sight.
                let room = bounds.size.width - padding * 2.0 - CURSOR;
                let at = line.x_for_index(cursor);
                let kept = window.use_keyed_state(id, cx, |_, _| Kept::default());
                let offset = if active {
                    let longest = (line.width - room).max(px(0.0));
                    let before = kept.read(cx).offset;
                    before.min(longest).min(at).max(at - room)
                } else {
                    px(0.0)
                };
                kept.update(cx, |kept, _| kept.offset = offset);

                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                (line, placeholder, at, offset, style.color, hitbox, kept)
            },
            move |bounds, (line, placeholder, at, offset, colour, hitbox, kept), window, cx| {
                let height = window.line_height();
                let start = point(
                    bounds.origin.x + padding - offset,
                    bounds.origin.y + (bounds.size.height - height) / 2.0,
                );
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    if let Some(range) = &selected {
                        let from = line.x_for_index(range.start);
                        // The line break itself shows as a small space.
                        let after = if onwards { px(6.0) } else { px(0.0) };
                        let width = line.x_for_index(range.end) - from + after;
                        let origin = start + point(from, px(0.0));
                        window
                            .paint_quad(fill(Bounds::new(origin, size(width, height)), selection));
                    }
                    let write = |line: &ShapedLine, at, window: &mut Window, cx: &mut App| {
                        // A text that cannot be drawn leaves the field empty.
                        let _ = line.paint(at, height, TextAlign::Left, None, window, cx);
                    };
                    write(&line, start, window, cx);
                    if let Some(placeholder) = &placeholder {
                        let after = if active { CURSOR } else { px(0.0) };
                        write(placeholder, start + point(after, px(0.0)), window, cx);
                    }
                    if active && selected.is_none() {
                        let top = bounds.origin.y + (bounds.size.height - cursor_height) / 2.0;
                        let area =
                            Bounds::new(point(start.x + at, top), size(CURSOR, cursor_height));
                        window.paint_quad(fill(area, colour));
                    }
                });
                if !clickable {
                    return;
                }
                // The pointer says that text is typed and chosen here.
                window.set_cursor_style(CursorStyle::IBeam, &hitbox);
                let pointed = Rc::new(pointed);
                let drawn = (line.clone(), hitbox.clone(), kept.clone(), pointed.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    let (line, hitbox, kept, pointed) = &drawn;
                    // A selection follows the pointer past the ends of a field
                    // of one line, and from line to line in one of several.
                    let follows = if among {
                        hitbox.is_hovered(window)
                    } else {
                        kept.read(cx).held
                    };
                    if phase == DispatchPhase::Bubble
                        && event.pressed_button == Some(MouseButton::Left)
                        && follows
                    {
                        let at = nearest(line, event.position.x - start.x);
                        pointed(&Pointer::Drag { at }, window, cx);
                    }
                });
                let released = kept.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, cx| {
                    released.update(cx, |kept, _| kept.held = false);
                });
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    // The hit box tells whether something covers the field.
                    if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                        return;
                    }
                    let x = event.position.x - start.x;
                    // The cursor goes to the closest boundary; a word is taken
                    // by the character under the pointer.
                    let boundary = nearest(&line, x);
                    let under = line.index_for_x(x).filter(|_| event.click_count > 1);
                    let at = under.unwrap_or(boundary);
                    match event.button {
                        MouseButton::Left => {
                            kept.update(cx, |kept, _| kept.held = true);
                            let press = Pointer::Press {
                                at,
                                clicks: event.click_count,
                                extend: event.modifiers.shift,
                            };
                            pointed(&press, window, cx);
                        }
                        MouseButton::Right => {
                            let position = event.position;
                            pointed(&Pointer::Menu { at, position }, window, cx);
                        }
                        _ => {}
                    }
                });
            },
        )
    }
}

/// The boundary between characters closest to a position in a line.
fn nearest(line: &ShapedLine, x: Pixels) -> usize {
    let found = line.closest_index_for_x(x);
    // Past the start of the last character, the layout always answers its end.
    if found == line.text.len()
        && let Some((last, _)) = line.text.char_indices().next_back()
        && x - line.x_for_index(last) < line.width - x
    {
        return last;
    }
    found
}
