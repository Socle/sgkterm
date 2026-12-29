// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The line SGKterm types, when asked to, in a shell it opens, so that the
//! shell says when each command starts and ends (`OSC 133`). No file of the user
//! or of a server is changed, and what their shell already does at those moments
//! stays. Only bash and zsh are typed into; bash older than 4.4 cannot say when
//! a command starts, and so tells of none.

use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

/// The silence after which a shell is taken to await its first command.
const QUIET: Duration = Duration::from_millis(500);
/// The longest that silence is awaited.
const PATIENCE: Duration = Duration::from_secs(6);
/// The longest what the line shows is held back, should it never end.
const HELD: Duration = Duration::from_secs(3);
/// The most held back.
const MOST: usize = 64 * 1024;

/// What the line writes once it has run: what came before is not shown.
const END: &[u8] = b"\x1b]133;sgk\x07";

/// One line both shells read. It starts with a space, which shells told to do so
/// keep out of their history, and does nothing the second time.
pub const LINE: &str = concat!(
    " if [ -n \"$ZSH_VERSION\" ]; then eval '",
    "autoload -Uz add-zsh-hook; ",
    "_sgk_c() { local c=${1//\\\\/\\\\\\\\}; c=\"${(j:\\n:)${(@f)c}}\"; ",
    "printf \"\\033]133;E;%s\\007\\033]133;C\\007\" \"${c//[[:cntrl:]]/ }\" }; ",
    "_sgk_m=$(printf \"\\033]133;B\\007\"); ",
    "_sgk_s=$(printf \"\\033]133;B;k=s\\007\"); ",
    "_sgk_r=$(printf \"\\033]133;B;k=r\\007\"); ",
    "_sgk_b() { [[ $PS1 == *$_sgk_m* ]] || PS1=\"$PS1%{$_sgk_m%}\"; ",
    "[[ $PS2 == *$_sgk_s* ]] || PS2=\"$PS2%{$_sgk_s%}\"; ",
    "[[ -z $RPROMPT || $RPROMPT == *$_sgk_r* ]] || RPROMPT=\"%{$_sgk_r%}$RPROMPT\" }; ",
    "_sgk_d() { printf \"\\033]133;D;%s\\007\" $?; ",
    "precmd_functions=(${precmd_functions:#_sgk_b} _sgk_b) }; ",
    "add-zsh-hook preexec _sgk_c; add-zsh-hook precmd _sgk_d; add-zsh-hook precmd _sgk_b",
    "'; elif [ -n \"$BASH_VERSION\" ]; then command -v _sgk_d >/dev/null || eval '",
    "_sgk_d() { local s=$?; printf \"\\033]133;D;%s\\007\" $s; return $s; }; ",
    "_sgk_b() { case $BASH_VERSION:$PS1 in [1-3].*|4.[0-3].*|*\"133;B\"*) ;; ",
    "*) PS1=\"$PS1\\\\[\\\\033]133;B\\\\007\\\\]\";; esac; ",
    "case $BASH_VERSION:$PS2 in [1-3].*|4.[0-3].*|*\"133;B\"*) ;; ",
    "*) PS2=\"$PS2\\\\[\\\\033]133;B;k=s\\\\007\\\\]\";; esac; }; ",
    "_sgk_p=$PROMPT_COMMAND; PROMPT_COMMAND=\"_sgk_d; eval \\\"\\$_sgk_p\\\"; _sgk_b\"; ",
    "PS0=\"\\033]133;C\\007$PS0\"",
    // Bash keeps the line it runs in its history: it takes it out, unless it
    // was told to leave it out already.
    "'; case $(history 1) in *_sgk_d*) ",
    "history -d $(history 1 | { read -r n _; echo $n; });; esac",
    "; fi; printf '\\033]133;sgk\\007'"
);

/// Names the folder of the user's own zsh files while zsh reads ours first.
pub const ZSH_THEIRS: &str = "SGKTERM_ZDOTDIR";

/// What zsh reads first when SGKterm starts it: it gives the user's folder back
/// to zsh, reads their file, then adds the signals. Nothing is typed, so nothing
/// goes to the history.
const ZSH_START: &str = r#"# Written by SGKterm, each time it starts zsh: changes are lost.
if [[ -n ${SGKTERM_ZDOTDIR+x} ]]; then
    export ZDOTDIR=$SGKTERM_ZDOTDIR
    unset SGKTERM_ZDOTDIR
else
    unset ZDOTDIR
fi
[[ -f ${ZDOTDIR:-$HOME}/.zshenv ]] && source ${ZDOTDIR:-$HOME}/.zshenv
if [[ -o interactive ]]; then
    autoload -Uz add-zsh-hook
    _sgk_c() {
        local c=${1//\\/\\\\}
        c="${(j:\n:)${(@f)c}}"
        printf "\033]133;E;%s\007\033]133;C\007" "${c//[[:cntrl:]]/ }"
    }
    _sgk_m=$'%{\e]133;B\a%}'
    _sgk_s=$'%{\e]133;B;k=s\a%}'
    _sgk_r=$'%{\e]133;B;k=r\a%}'
    _sgk_b() {
        [[ $PS1 == *"$_sgk_m"* ]] || PS1+=$_sgk_m
        [[ $PS2 == *"$_sgk_s"* ]] || PS2+=$_sgk_s
        [[ -z $RPROMPT || $RPROMPT == *"$_sgk_r"* ]] || RPROMPT=$_sgk_r$RPROMPT
    }
    # The end of the prompt is added after the user's hooks have built it.
    _sgk_d() {
        printf "\033]133;D;%s\007" $?
        precmd_functions=(${precmd_functions:#_sgk_b} _sgk_b)
    }
    add-zsh-hook preexec _sgk_c
    add-zsh-hook precmd _sgk_d
    add-zsh-hook precmd _sgk_b
fi
"#;

/// Writes in `folder` the file zsh is to read first.
pub fn write_zsh_start(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join(".zshenv"), ZSH_START)
}

/// Why the commands of a terminal cannot be gone through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfollowed {
    /// The settings keep shells from being made to signal their commands.
    Off,
    /// Nothing is typed in the shells of servers: the settings say so.
    NotAsked,
    /// It was asked since this server was opened.
    NextConnection,
    /// `tmux` keeps the signals of its shells to itself.
    Tmux,
    /// The shell signals nothing: it is neither bash nor zsh, or too old.
    Shell,
}

/// What is known of a terminal and of the settings, about its commands.
#[derive(Debug, Clone, Copy, Default)]
pub struct Followed {
    /// The shell signalled something.
    pub heard: bool,
    /// The terminal is that of a server.
    pub remote: bool,
    /// Its server is opened in `tmux`.
    pub tmux: bool,
    /// The server was asked to signal its commands when opened.
    pub sent: bool,
    /// Shells may be made to signal their commands.
    pub allowed: bool,
    /// Those of servers are now asked to.
    pub wanted: bool,
}

/// Why the commands cannot be gone through, if so.
pub fn unfollowed(terminal: &Followed) -> Option<Unfollowed> {
    let Followed {
        heard,
        remote,
        tmux,
        sent,
        allowed,
        wanted,
    } = *terminal;
    if heard {
        return None;
    }
    Some(if !allowed {
        Unfollowed::Off
    } else if !remote {
        Unfollowed::Shell
    } else if tmux {
        Unfollowed::Tmux
    } else if sent {
        Unfollowed::Shell
    } else if wanted {
        Unfollowed::NextConnection
    } else {
        Unfollowed::NotAsked
    })
}

/// The command asking a server which shell the account has.
pub const ASK: &str = "printf %s \"$SHELL\"";

/// Whether the shell at that path is one the line is written for.
pub fn understood(shell: &str) -> bool {
    matches!(shell.trim().rsplit('/').next(), Some("bash" | "zsh"))
}

/// The opening of a terminal being made to signal its commands: the shell is
/// let settle, the line is typed, and what typing it shows is held back until it
/// has run. Time is given, never read.
#[derive(Debug)]
pub struct Opening {
    state: State,
}

#[derive(Debug)]
enum State {
    /// The shell starts: `quiet` is when it will have said nothing for long
    /// enough, once it said something.
    Settling {
        quiet: Option<Instant>,
        latest: Instant,
    },
    /// The line is typed.
    Hiding {
        held: Vec<u8>,
        until: Instant,
    },
    Done,
}

/// What time asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Due {
    /// Nothing yet.
    Nothing,
    /// The line is to be typed now.
    Type,
    /// The line never ended: what was held back is to be shown.
    Show(Vec<u8>),
}

impl Opening {
    /// A shell started at `now`.
    pub fn new(now: Instant) -> Self {
        Self {
            state: State::Settling {
                quiet: None,
                latest: now + PATIENCE,
            },
        }
    }

    /// Whether the opening is over: output goes by and typing may begin.
    pub fn done(&self) -> bool {
        matches!(self.state, State::Done)
    }

    /// When [`Self::due`] has something to say; none once done.
    pub fn deadline(&self) -> Option<Instant> {
        match &self.state {
            State::Settling { quiet, latest } => Some(quiet.map_or(*latest, |q| q.min(*latest))),
            State::Hiding { until, .. } => Some(*until),
            State::Done => None,
        }
    }

    /// What `now` asks for.
    pub fn due(&mut self, now: Instant) -> Due {
        if self.deadline().is_none_or(|deadline| now < deadline) {
            return Due::Nothing;
        }
        match std::mem::replace(&mut self.state, State::Done) {
            State::Settling { .. } => {
                self.state = State::Hiding {
                    held: Vec::new(),
                    until: now + HELD,
                };
                Due::Type
            }
            State::Hiding { held, .. } => Due::Show(held),
            State::Done => Due::Nothing,
        }
    }

    /// Output of the shell, come at `now`. Gives what of it is to be shown.
    pub fn output(&mut self, bytes: Vec<u8>, now: Instant) -> Vec<u8> {
        match &mut self.state {
            State::Settling { quiet, .. } => {
                *quiet = Some(now + QUIET);
                bytes
            }
            State::Hiding { held, .. } => {
                held.extend(bytes);
                let end = held.windows(END.len()).position(|part| part == END);
                if let Some(end) = end {
                    // The line of the old prompt is cleared for the new one.
                    let mut shown = b"\r\x1b[2K".to_vec();
                    shown.extend_from_slice(&held[end + END.len()..]);
                    self.state = State::Done;
                    return shown;
                }
                if held.len() <= MOST {
                    return Vec::new();
                }
                let held = std::mem::take(held);
                self.state = State::Done;
                held
            }
            State::Done => bytes,
        }
    }
}
