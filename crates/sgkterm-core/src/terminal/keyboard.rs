// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What programs ask of the keyboard with the protocol of kitty. The emulator
//! can keep it too, but its stack, once full, takes from another list and ends
//! the application: a server could do that. So it is kept here, bounded, and
//! only what is honoured is remembered and said.

/// Keys that could be taken for others are told apart: the only level honoured.
const DISAMBIGUATE: u8 = 1;
/// The levels a program may keep to return to.
const DEPTH: usize = 16;

/// What a program says about the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Request {
    /// What is in force?
    Query,
    /// Keep a new level above the others.
    Push(u16),
    /// Give back this many levels.
    Pop(u16),
    /// Change the level in force: replace (1), add (2) or take away (3).
    Set(u16, u16),
}

impl Request {
    /// The request of a sequence `CSI` sign parameters `u`, without its first
    /// bracket nor its last letter.
    pub(super) fn read(sequence: &[u8]) -> Option<Self> {
        let (&sign, parameters) = sequence.split_first()?;
        let parameters = std::str::from_utf8(parameters).ok()?;
        // Only digits come here: a number too large is the largest.
        let mut numbers = parameters
            .split(';')
            .map(|number| (!number.is_empty()).then(|| number.parse().unwrap_or(u16::MAX)));
        let first = numbers.next()?;
        let second = numbers.next().flatten();
        match sign {
            b'?' if first.is_none() => Some(Self::Query),
            b'>' => Some(Self::Push(first.unwrap_or(0))),
            b'<' => Some(Self::Pop(first.unwrap_or(1).max(1))),
            b'=' => Some(Self::Set(first.unwrap_or(0), second.unwrap_or(1))),
            _ => None,
        }
    }
}

/// The levels of one screen.
#[derive(Debug, Default, Clone)]
struct Stack(Vec<u8>);

impl Stack {
    fn flags(&self) -> u8 {
        self.0.last().copied().unwrap_or(0)
    }

    fn push(&mut self, flags: u8) {
        if self.0.len() == DEPTH {
            self.0.remove(0);
        }
        self.0.push(flags);
    }
}

/// The two screens have their own levels: what a full screen program asks ends
/// with it.
#[derive(Debug, Default)]
pub(super) struct Keyboard {
    main: Stack,
    alternate: Stack,
    /// What was there when the command running started.
    before: Option<(Stack, Stack)>,
}

impl Keyboard {
    /// Takes a request made on a screen; says the reply, if one is due.
    pub(super) fn take(&mut self, request: Request, alternate: bool) -> Option<String> {
        let stack = if alternate {
            &mut self.alternate
        } else {
            &mut self.main
        };
        let honoured = |flags: u16| u8::try_from(flags & u16::from(DISAMBIGUATE)).unwrap_or(0);
        match request {
            Request::Query => return Some(format!("\x1b[?{}u", stack.flags())),
            Request::Push(flags) => stack.push(honoured(flags)),
            Request::Pop(levels) => {
                let kept = stack.0.len().saturating_sub(levels.into());
                stack.0.truncate(kept);
            }
            Request::Set(flags, how) => {
                let current = stack.flags();
                let new = match how {
                    2 => current | honoured(flags),
                    3 => current & !honoured(flags),
                    _ => honoured(flags),
                };
                stack.0.pop();
                stack.push(new);
            }
        }
        None
    }

    /// A command starts: what it asks will not outlive it.
    pub(super) fn command_started(&mut self) {
        self.before = Some((self.main.clone(), self.alternate.clone()));
    }

    /// A program that died without giving back what it asked for leaves what
    /// was there before it; nothing, if the shell did not say when it started.
    pub(super) fn command_ended(&mut self) {
        (self.main, self.alternate) = self.before.take().unwrap_or_default();
    }

    pub(super) fn disambiguates(&self, alternate: bool) -> bool {
        let stack = if alternate {
            &self.alternate
        } else {
            &self.main
        };
        stack.flags() & DISAMBIGUATE != 0
    }
}
