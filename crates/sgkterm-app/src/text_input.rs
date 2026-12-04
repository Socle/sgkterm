// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What views that take typed text share: the input method hands them what it
//! composes and commits.

use gpui::Context;

/// A view text is typed into.
pub trait TextInput: Sized + 'static {
    /// The text being composed by the input method.
    fn composing(&mut self) -> &mut String;

    /// The same, to be read.
    fn composed(&self) -> &str;

    /// Types text where the keyboard is.
    fn type_text(&mut self, text: &str, cx: &mut Context<Self>);
}

/// Receives the text of the input method for a [`TextInput`] view. What a field
/// holds is never handed back to the system: it may be a secret.
macro_rules! text_input {
    ($view:ty) => {
        impl gpui::EntityInputHandler for $view {
            fn text_for_range(
                &mut self,
                _: std::ops::Range<usize>,
                _: &mut Option<std::ops::Range<usize>>,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> Option<String> {
                None
            }

            fn selected_text_range(
                &mut self,
                _: bool,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> Option<gpui::UTF16Selection> {
                let composed = $crate::text_input::TextInput::composed(self);
                let end = composed.encode_utf16().count();
                Some(gpui::UTF16Selection {
                    range: end..end,
                    reversed: false,
                })
            }

            fn marked_text_range(
                &self,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> Option<std::ops::Range<usize>> {
                let composed = $crate::text_input::TextInput::composed(self);
                (!composed.is_empty()).then(|| 0..composed.encode_utf16().count())
            }

            fn unmark_text(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) {
                $crate::text_input::TextInput::composing(self).clear();
                cx.notify();
            }

            fn replace_text_in_range(
                &mut self,
                _: Option<std::ops::Range<usize>>,
                text: &str,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                $crate::text_input::TextInput::composing(self).clear();
                // The space bar presses a button: it is not typed anywhere.
                if !text.is_empty() {
                    $crate::text_input::TextInput::type_text(self, text, cx);
                }
                cx.notify();
            }

            fn replace_and_mark_text_in_range(
                &mut self,
                _: Option<std::ops::Range<usize>>,
                new_text: &str,
                _: Option<std::ops::Range<usize>>,
                _: &mut gpui::Window,
                cx: &mut gpui::Context<Self>,
            ) {
                new_text.clone_into($crate::text_input::TextInput::composing(self));
                cx.notify();
            }

            fn bounds_for_range(
                &mut self,
                _: std::ops::Range<usize>,
                element_bounds: gpui::Bounds<gpui::Pixels>,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> Option<gpui::Bounds<gpui::Pixels>> {
                Some(element_bounds)
            }

            fn character_index_for_point(
                &mut self,
                _: gpui::Point<gpui::Pixels>,
                _: &mut gpui::Window,
                _: &mut gpui::Context<Self>,
            ) -> Option<usize> {
                None
            }
        }
    };
}

pub(crate) use text_input;
