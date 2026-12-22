// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Drawing of the cells of a terminal.

use std::{collections::HashMap, sync::Arc};

use gpui::{
    App, Bounds, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, Font, FontStyle,
    FontWeight, GlobalElementId, InspectorElementId, LayoutId, MouseButton, MouseMoveEvent, Pixels,
    Point, RenderImage, SharedString, StrikethroughStyle, Style, TextAlign, TextRun,
    UnderlineStyle, Window, fill, font, outline, point, px, relative, size,
};
use sgkterm_core::{
    geometry::CellGrid,
    terminal::{CursorShape, Screen},
};

use crate::{
    appearance,
    terminal_view::{Placement, TerminalView},
};

/// The element drawing a terminal view.
pub struct TerminalElement {
    view: Entity<TerminalView>,
}

impl TerminalElement {
    /// The drawing of a view.
    pub fn new(view: Entity<TerminalView>) -> Self {
        Self { view }
    }
}

/// What is needed to draw one frame.
pub struct Frame {
    screen: Screen,
    composing: String,
    face: Font,
    cell_width: Pixels,
    font_size: f32,
    line_height: f32,
    images: HashMap<u32, Arc<RenderImage>>,
    /// The thumb of the history and how it is drawn.
    thumb: Option<(Bounds<Pixels>, gpui::Hsla)>,
}

struct Painter<'a> {
    face: &'a Font,
    cell_width: Pixels,
    origin: Point<Pixels>,
    font_size: f32,
    line_height: f32,
}

impl Painter<'_> {
    fn cell(&self, column: usize, row: usize) -> Point<Pixels> {
        self.origin
            + point(
                self.cell_width * column as f32,
                px(self.line_height) * row as f32,
            )
    }

    fn cells(&self, column: usize, row: usize, width: usize) -> Bounds<Pixels> {
        Bounds::new(
            self.cell(column, row),
            size(self.cell_width * width as f32, px(self.line_height)),
        )
    }

    /// Writes a text; `grouped` text is laid one character per cell.
    fn write(
        &self,
        at: Point<Pixels>,
        text: SharedString,
        run: TextRun,
        grouped: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let width = grouped.then_some(self.cell_width);
        let line = window
            .text_system()
            .shape_line(text, px(self.font_size), &[run], width);
        // A line that cannot be drawn leaves its cells empty.
        let _ = line.paint(at, px(self.line_height), TextAlign::Left, None, window, cx);
    }

    fn run(&self, len: usize, colour: gpui::Hsla) -> TextRun {
        TextRun {
            len,
            font: self.face.clone(),
            color: colour,
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let face = font(appearance::font_family(cx));
        let (font_size, line_height) = (appearance::font_size(cx), appearance::line_height(cx));
        let text = window.text_system();
        let font_id = text.resolve_font(&face);
        let cell_width = text
            .em_advance(font_id, px(font_size))
            .unwrap_or(px(font_size * 0.6));
        let grid = CellGrid::fitting(
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
            f32::from(cell_width),
            line_height,
        );
        let (screen, composing, images, dropped, thumb) = self.view.update(cx, |view, cx| {
            view.place(Placement { bounds, grid }, cx);
            let screen = view.terminal.screen();
            let (images, dropped) = view.images_for(&screen);
            let sought = view.bar_is_sought();
            let thumb = view.scrollbar(f32::from(bounds.size.height)).map(|bar| {
                let (width, shade) = if sought { (10.0, 0.55) } else { (6.0, 0.25) };
                let area = Bounds::new(
                    point(bounds.right() - px(width), bounds.origin.y + px(bar.top)),
                    size(px(width), px(bar.height)),
                );
                let mut colour = appearance::colour(view.terminal.foreground());
                colour.a = shade;
                (area, colour)
            });
            (screen, view.composing.clone(), images, dropped, thumb)
        });
        for image in dropped {
            // An image the display no longer has is nothing to draw.
            let _ = window.drop_image(image);
        }
        Frame {
            screen,
            composing,
            face,
            cell_width,
            font_size,
            line_height,
            images,
            thumb,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A selection goes on beyond the terminal, where only the window hears
        // the pointer.
        if self.view.read(cx).is_selecting() {
            let view = self.view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left)
                {
                    view.update(cx, |view, cx| view.drag_selection(event.position, cx));
                }
            });
        }
        // So is the thumb of the history followed.
        if self.view.read(cx).holds_bar() {
            let view = self.view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left)
                {
                    view.update(cx, |view, cx| view.drag_bar(event.position, cx));
                }
            });
        }
        let focus = self.view.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.view.clone()),
            cx,
        );
        let painter = Painter {
            face: &frame.face,
            cell_width: frame.cell_width,
            origin: bounds.origin,
            font_size: frame.font_size,
            line_height: frame.line_height,
        };

        for (row, content) in frame.screen.rows.iter().enumerate() {
            for background in &content.backgrounds {
                let area = painter.cells(background.column, row, background.width);
                window.paint_quad(fill(area, appearance::colour(background.colour)));
            }
            for slice in &content.pictures {
                let Some(image) = frame.images.get(&slice.picture.id) else {
                    continue;
                };
                // The whole picture, of which this row shows its part.
                let here = painter.cells(slice.column, row, slice.columns);
                let whole = Bounds::new(
                    here.origin - point(px(0.0), px(frame.line_height) * slice.row as f32),
                    size(
                        painter.cell_width * slice.picture.columns as f32,
                        px(frame.line_height) * slice.rows as f32,
                    ),
                );
                // A picture that cannot be drawn leaves its cells empty.
                let _ = window.paint_image(
                    here,
                    whole,
                    gpui::Corners::default(),
                    image.clone(),
                    0,
                    false,
                );
            }
            for run in &content.runs {
                let colour = appearance::colour(run.foreground);
                let mut style = painter.run(run.text.len(), colour);
                if run.bold {
                    style.font.weight = FontWeight::BOLD;
                }
                if run.italic {
                    style.font.style = FontStyle::Italic;
                }
                if run.underline {
                    style.underline = Some(UnderlineStyle {
                        color: Some(colour),
                        thickness: px(1.0),
                        wavy: false,
                    });
                }
                if run.strikeout {
                    style.strikethrough = Some(StrikethroughStyle {
                        color: Some(colour),
                        thickness: px(1.0),
                    });
                }
                let at = painter.cell(run.column, row);
                let text = SharedString::from(run.text.clone());
                painter.write(at, text, style, !run.single, window, cx);
            }
        }

        if let Some((area, colour)) = frame.thumb {
            window.paint_quad(fill(area, colour).corner_radii(px(3.0)));
        }

        // Over the text, faint: the command the user went to.
        if let Some((row, rows)) = frame.screen.chosen {
            let top = bounds.origin.y + px(frame.line_height * row as f32);
            let height = px(frame.line_height * rows as f32);
            let mut colour = appearance::colour(self.view.read(cx).terminal.foreground());
            let band = Bounds::new(point(bounds.origin.x, top), size(bounds.size.width, height));
            colour.a = 0.12;
            window.paint_quad(fill(band, colour));
            colour.a = 0.8;
            window.paint_quad(fill(
                Bounds::new(band.origin - point(px(4.0), px(0.0)), size(px(3.0), height)),
                colour,
            ));
        }

        let Some(cursor) = frame.screen.cursor else {
            return;
        };
        let at = painter.cell(cursor.column, cursor.row);
        let area = painter.cells(cursor.column, cursor.row, 1);
        let colour = appearance::colour(cursor.colour);
        let background = appearance::colour(frame.screen.background);

        if !frame.composing.is_empty() {
            let mut style = painter.run(frame.composing.len(), colour);
            style.underline = Some(UnderlineStyle {
                color: Some(colour),
                thickness: px(1.0),
                wavy: false,
            });
            style.background_color = Some(background);
            let text = SharedString::from(frame.composing.clone());
            painter.write(at, text, style, false, window, cx);
        } else if !focus.is_focused(window) || !window.is_window_active() {
            window.paint_quad(outline(area, colour, gpui::BorderStyle::Solid));
        } else {
            match cursor.shape {
                CursorShape::Block => {
                    window.paint_quad(fill(area, colour));
                    let under = frame.screen.rows[cursor.row].character_at(cursor.column);
                    if let Some(under) = under {
                        let style = painter.run(under.len(), background);
                        painter.write(at, under.into(), style, false, window, cx);
                    }
                }
                CursorShape::Underline => {
                    let line = Bounds::new(
                        area.origin + point(px(0.0), area.size.height - px(2.0)),
                        size(area.size.width, px(2.0)),
                    );
                    window.paint_quad(fill(line, colour));
                }
                CursorShape::Beam => {
                    let line = Bounds::new(area.origin, size(px(2.0), area.size.height));
                    window.paint_quad(fill(line, colour));
                }
            }
        }
    }
}
