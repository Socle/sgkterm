// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window of the system that chooses files and folders. Where the system
//! cannot open one, which happens on a Linux desktop without a portal, it is
//! said: a button that does nothing explains nothing.

use std::path::PathBuf;

use gpui::{AsyncApp, PromptLevel};
use sgkterm_core::i18n::Text;

use crate::Preferences;

/// What was chosen, awaited from the answer of the window. `None` when it was
/// closed, or could not be opened, which is then said.
pub async fn chosen<A, E, F>(answer: F, cx: &mut AsyncApp) -> Option<Vec<PathBuf>>
where
    F: Future<Output = Result<Result<Option<Vec<PathBuf>>, A>, E>>,
{
    match answer.await {
        Ok(Ok(paths)) => paths,
        Ok(Err(_)) => {
            cx.update(|cx| {
                let language = cx.global::<Preferences>().language;
                // A desktop may tell no window as the active one: the first, then.
                if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                    let _ = window.update(cx, |_, window, cx| {
                        // Only to be read: nothing awaits the answer.
                        drop(window.prompt(
                            PromptLevel::Warning,
                            language.text(Text::FileWindowMissing),
                            Some(language.text(Text::FileWindowMissingHelp)),
                            &["OK"],
                            cx,
                        ));
                    });
                }
            });
            None
        }
        Err(_) => None,
    }
}
