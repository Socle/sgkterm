// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The colouring of commands: a small reading of the shell, enough to tell the
//! parts of a snippet apart. It is only a display: what is sent is the text as
//! written, and every part of it is kept here.

use crate::snippets::placeholder_length;

/// What a part of a command is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    /// Anything else.
    Plain,
    /// The name of a command, or a word the shell reads before one.
    Command,
    /// An option, written with dashes.
    Option,
    /// A quoted string.
    Text,
    /// A variable of the shell, or of the snippet.
    Variable,
    /// A comment.
    Comment,
}

/// A part of a line and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// Its characters, as written.
    pub text: String,
    /// What it is.
    pub token: Token,
}

/// The words after which a command is still awaited.
const BEFORE_A_COMMAND: [&str; 15] = [
    "!", "do", "elif", "else", "env", "exec", "if", "nice", "nohup", "sudo", "then", "time",
    "until", "while", "xargs",
];

#[derive(Clone, Copy, PartialEq)]
enum Quote {
    None,
    Single,
    Double,
}

/// Where the reading is, from one line to the next.
struct Reading {
    quote: Quote,
    /// Whether the next word names a command.
    command: bool,
    /// Whether the next word is what an option of `sudo` takes.
    argument: bool,
    /// Whether the word being read gives a variable its value.
    assigning: bool,
}

/// A line being coloured.
#[derive(Default)]
struct Line(Vec<Span>);

impl Line {
    /// Adds some characters, joined to those before when they are alike.
    fn push(&mut self, token: Token, text: &str) {
        match self.0.last_mut() {
            Some(last) if last.token == token => last.text.push_str(text),
            _ => self.0.push(Span {
                text: text.to_owned(),
                token,
            }),
        }
    }
}

/// The length of the variable of the shell a text starts with.
fn variable_length(text: &str) -> Option<usize> {
    let after = text.strip_prefix('$')?;
    let first = after.chars().next()?;
    if first == '{' {
        return after.find('}').map(|end| end + 2);
    }
    if first.is_ascii_alphabetic() || first == '_' {
        let name = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        return Some(name + 1);
    }
    (first.is_ascii_digit() || "?!#$@*-".contains(first)).then_some(2)
}

/// The length of the word a text starts with: up to a space, an operator, a
/// quote or a variable.
fn word_length(text: &str) -> usize {
    let mut characters = text.char_indices();
    while let Some((at, character)) = characters.next() {
        let ends = character.is_whitespace()
            || ";|&()<>'\"$`".contains(character)
            || placeholder_length(&text[at..]).is_some();
        if ends {
            return at;
        }
        // What is escaped belongs to the word.
        if character == '\\' {
            characters.next();
        }
    }
    text.len()
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

impl Reading {
    /// What a word standing on its own is.
    fn word(&mut self, word: &str) -> Token {
        if word == "\\" {
            return Token::Plain;
        }
        if std::mem::take(&mut self.argument) {
            return Token::Plain;
        }
        let option = word.len() > 1 && word.starts_with('-');
        if !self.command {
            return if option { Token::Option } else { Token::Plain };
        }
        if is_assignment(word) {
            self.assigning = true;
            Token::Plain
        } else if option {
            // The options of a word such as `sudo`, whose command comes later.
            self.argument = matches!(word, "-u" | "-g");
            Token::Option
        } else {
            self.command = BEFORE_A_COMMAND.contains(&word);
            Token::Command
        }
    }

    /// A string or a variable standing where a word does.
    fn value(&mut self) {
        // The value of an assignment leaves the command to come.
        if !self.assigning {
            self.command = false;
        }
    }

    /// Reads what a line starts with, and says how much of it was.
    fn step(&mut self, whole: &str, at: usize, line: &mut Line) -> usize {
        let text = &whole[at..];
        // A variable of the snippet is filled before the shell reads anything.
        if self.quote != Quote::None
            && let Some(length) = placeholder_length(text)
        {
            line.push(Token::Variable, &text[..length]);
            return length;
        }
        match self.quote {
            Quote::Single => {
                let length = text
                    .char_indices()
                    .find_map(|(at, character)| {
                        if character == '\'' {
                            Some(at + 1)
                        } else {
                            placeholder_length(&text[at..]).map(|_| at)
                        }
                    })
                    .unwrap_or(text.len());
                if text[..length].ends_with('\'') {
                    self.quote = Quote::None;
                }
                line.push(Token::Text, &text[..length]);
                length
            }
            Quote::Double => {
                if let Some(length) = variable_length(text) {
                    line.push(Token::Variable, &text[..length]);
                    return length;
                }
                let mut characters = text.chars();
                let first = characters.next().map_or(1, char::len_utf8);
                let length = match text.as_bytes().first() {
                    Some(b'\\') => first + characters.next().map_or(0, char::len_utf8),
                    Some(b'"') => {
                        self.quote = Quote::None;
                        first
                    }
                    _ => first,
                };
                line.push(Token::Text, &text[..length]);
                length
            }
            Quote::None => self.unquoted(whole, at, line),
        }
    }

    fn unquoted(&mut self, whole: &str, at: usize, line: &mut Line) -> usize {
        let text = &whole[at..];
        let before = whole[..at].chars().next_back();
        let starts_word = before.is_none_or(|c| c.is_whitespace() || ";|&(".contains(c));
        if let Some(length) = placeholder_length(text) {
            self.value();
            line.push(Token::Variable, &text[..length]);
            return length;
        }
        let Some(first) = text.chars().next() else {
            return 0;
        };
        match first {
            '#' if starts_word => {
                line.push(Token::Comment, text);
                return text.len();
            }
            '\'' | '"' => {
                self.value();
                self.quote = if first == '"' {
                    Quote::Double
                } else {
                    Quote::Single
                };
                line.push(Token::Text, &text[..1]);
                return 1;
            }
            '$' => {
                if let Some(length) = variable_length(text) {
                    self.value();
                    line.push(Token::Variable, &text[..length]);
                    return length;
                }
                if text.starts_with("$(") {
                    self.command = true;
                    line.push(Token::Plain, &text[..2]);
                    return 2;
                }
            }
            // `>&2` and `&>` send output elsewhere: no command follows.
            '&' if before == Some('>') || text.starts_with("&>") => {}
            ';' | '|' | '&' | '(' | '`' => {
                self.command = true;
                self.argument = false;
            }
            ')' | '<' | '>' => {}
            _ if first.is_whitespace() => self.assigning = false,
            _ => {
                let length = word_length(text);
                let token = if starts_word {
                    self.word(&text[..length])
                } else {
                    Token::Plain
                };
                line.push(token, &text[..length]);
                return length;
            }
        }
        let length = first.len_utf8();
        line.push(Token::Plain, &text[..length]);
        length
    }

    /// Ends a line: unless it goes on, a command is awaited again.
    fn end(&mut self, line: &str) {
        let slashes = line.len() - line.trim_end_matches('\\').len();
        if self.quote == Quote::None && slashes.is_multiple_of(2) {
            self.command = true;
            self.argument = false;
            self.assigning = false;
        }
    }
}

/// The lines of a text, each cut into its parts.
pub fn highlight(text: &str) -> Vec<Vec<Span>> {
    let mut reading = Reading {
        quote: Quote::None,
        command: true,
        argument: false,
        assigning: false,
    };
    text.split('\n')
        .map(|written| {
            let mut line = Line::default();
            let mut at = 0;
            while at < written.len() {
                at += reading.step(written, at, &mut line);
            }
            reading.end(written);
            line.0
        })
        .collect()
}
