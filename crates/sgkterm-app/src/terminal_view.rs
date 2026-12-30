// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A terminal on screen, with its session.

mod scrollbar;

use std::{
    collections::BTreeMap,
    fs::File,
    ops::Range,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, Div, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, Modifiers, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollEvent, SharedString, Task,
    UTF16Selection, Window, anchored, deferred, div, prelude::*, px,
};
use sgkterm_core::{
    command_end::Watch,
    dialog::{Dialog, Role},
    edit::{Edits, Event as EditEvent},
    file_list::{self, FileList, Standing},
    geometry::{CellGrid, Wheel},
    i18n::{Language, Text},
    input::{
        MouseAction, MouseButton as Button, MouseEvent, MouseTracking, encode_focus, encode_mouse,
        encode_wheel_as_keys,
    },
    inventory::Alert,
    journal::Event,
    menu::{Entry, TerminalPlace, terminal_menu},
    origin::Origin,
    password_prompt::{self, Asker, Offer},
    recent::{self, Destination},
    recording,
    session::{Batch, Progress, Session, SessionEnd, SessionEvent, gather},
    sftp::{Kind, Way},
    shell_marks::{Followed, Unfollowed, unfollowed},
    ssh::{Answer, Hop, Question, Secret, SshError, SshRequest, connect, needs_ticket, printable},
    summary,
    sync::{Typed, mark_on_top},
    terminal::{CellPoint, Resizing, SelectionKind, Step, Terminal, TerminalEvent, TerminalSize},
    transfers::{Marker, News, Transfers},
    unseen::Unseen,
    updates,
    vault::SecretId,
    vault::VaultState,
};

use crate::{
    Preferences,
    actions::{
        self, Copy, CopyCommand, CopyOutput, Find, FindNewer, FindOlder, NextCommand, Paste,
        PreviousCommand,
    },
    agents, appearance,
    chooser_view::ChooserView,
    dialog_view::{DialogEvent, DialogView},
    editing,
    find_view::{FindEvent, FindView},
    icons::Icon,
    keys, logbook, preferences,
    secrets::Secrets,
    side_view,
    terminal_element::TerminalElement,
    vault_view::{GateEvent, VaultGate},
};

/// How often the files edited are looked at.
const EDIT_POLL: Duration = Duration::from_millis(1500);
/// The turn left to the interface between two batches of a long output.
const PAUSE: Duration = Duration::from_millis(4);

/// What a terminal view tells its window.
pub enum TerminalViewEvent {
    /// Something its tab may have to say happened.
    Unseen,
    /// What the tab shows of it changed: its title or a question.
    Changed,
    /// It was given the keyboard.
    Focused,
    /// Something was typed in it that other panes may receive too.
    Typed(Typed),
    /// A key was pressed in a session that ended: the user wants it back.
    Reconnect,
    /// The user validated the offer of a password in a synchronized terminal:
    /// every participant proposing one is to fill its own.
    FillEach,
    /// The user wants to keep a password for sudo, for this account name.
    AddSudoPassword(String),
    /// The settings that have shells signal their commands are asked for.
    CommandSettings,
    /// Its session is no longer opening: it reached its shell, or it is over.
    Settled,
    /// The program ended successfully: the view has nothing left to show.
    Finished,
    /// A file edited was saved: how it is to be written back is to be asked.
    AskEditWay {
        /// The edit.
        edit: u64,
        /// The name of the file.
        name: String,
    },
}

/// Where the terminal was last drawn.
#[derive(Clone, Copy)]
pub struct Placement {
    /// Bounds of the drawing.
    pub bounds: Bounds<Pixels>,
    /// Cells drawn in it.
    pub grid: CellGrid,
}

/// Between two scrolls of a selection held beyond the screen.
const DRAG_TICK: std::time::Duration = std::time::Duration::from_millis(50);

/// A terminal view.
pub struct TerminalView {
    pub terminal: Terminal,
    session: Option<Session>,
    /// A connection waiting for its turn to open.
    pending: Option<Box<SshRequest>>,
    /// Why the commands cannot be gone through, once it was tried.
    unfollowed: Option<Unfollowed>,
    /// Whether the server was asked to signal its commands when opened.
    sent_signals: bool,
    /// What the session was opened with, to open it again once it ended.
    kept: Option<Box<SshRequest>>,
    /// Where the session comes from, to open it again.
    pub origin: Origin,
    /// Whether its server asks to be confirmed before synchronized input.
    pub sensitive: bool,
    /// Whether it takes part in synchronized input: what is typed in it is then
    /// handed to the window, which delivers it.
    pub synchronized: bool,
    /// Whether the input of its tab is synchronized, with it or without.
    pub tab_synchronized: bool,
    /// Whether its tab holds other panes.
    pub shared: bool,
    /// Whether the session reached its shell.
    connected: bool,
    /// What its tab says until it is looked at.
    pub unseen: Unseen,
    name: String,
    title: Option<String>,
    /// The commands the shell signals, to tell when a long one ends.
    commands: Watch,
    /// The warning of the server of the session.
    pub alert: Option<Alert>,
    pub focus: FocusHandle,
    /// The question the session is asking, over the terminal.
    question: Option<Entity<DialogView>>,
    /// The vault being opened to answer that question.
    gate: Option<Entity<VaultGate>>,
    /// The question for which the vault is still to be proposed.
    propose: Option<u64>,
    /// The question a vault opened anywhere would answer.
    awaiting_vault: Option<u64>,
    /// Whether the gate shown was proposed by the question.
    proposed: bool,
    /// When the session started.
    started: Instant,
    /// The list of what may be put in a pane that holds nothing yet.
    chooser: Option<Entity<ChooserView>>,
    /// The destination to keep once the session proves it right.
    destination: Option<Destination>,
    /// Text being composed by the input method.
    pub composing: String,
    /// Where the menu of a right click is open.
    menu: Option<Point<Pixels>>,
    /// The search under way.
    find: Option<Entity<FindView>>,
    /// Where the pointer was last seen over the terminal.
    /// How far down the thumb of the history the pointer holds it.
    bar_grip: Option<f32>,
    /// The cell a plain click went down on.
    clicked: Option<CellPoint>,
    /// Whether the bar was last drawn stronger.
    bar_lit: bool,
    pointer: Option<Point<Pixels>>,
    /// Whether the user typed or pasted anything in this terminal.
    typed: bool,
    placement: Option<Placement>,
    wheel: Wheel,
    /// Button held since it went down on the terminal.
    pressed: Option<Button>,
    /// Cell of the last mouse report.
    reported: Option<(u16, u16)>,
    /// Reads the session; dropped, and so stopped, with the view.
    reading: Option<Task<()>>,
    flushing: Option<Task<()>>,
    /// What the machine said of itself, shown above the terminal.
    summary: Option<Vec<String>>,
    /// Said with it: another client is attached to the `tmux` session.
    tmux_shared: bool,
    /// The files of the server, once the user asked for them.
    files: Option<FileList>,
    /// The files fetched from the server and sent to it.
    transfers: Transfers,
    /// The files of the server being edited.
    edits: Edits,
    /// Whether the kept password is offered at the prompts of `sudo` and `su`.
    pub fill_passwords: bool,
    /// What its session writes of its output to a file, if anything.
    pub record: Option<recording::Kind>,
    /// The file being written, and when it began.
    recorder: Option<(recording::Recorder<std::fs::File>, Instant)>,
    /// The server this terminal is opened to, for the secrets it holds.
    hop: Option<Hop>,
    /// The prompt now asking for a password the vault can give.
    offer: Option<Offer>,
    /// Whether the program wrote to the clipboard since the user typed here.
    clipboard_written: bool,
    /// Whether the files edited are being looked at.
    watching_edits: bool,
    /// What was copied in the panel of files, to paste in a folder of this
    /// server: its path, and whether it is a folder.
    copied: Vec<(Vec<u8>, bool)>,
    /// Which size to take as the window is resized, and what waits to take it.
    resizing: Resizing,
    settling: Option<Task<()>>,
    /// Scrolls while a selection is held beyond the screen.
    dragging: Option<Task<()>>,
    /// Where the pointer of a selection was last: kept when it leaves the
    /// terminal, which forgets the pointer itself.
    dragged_to: Option<Point<Pixels>>,
    /// The pictures on the screen, ready for the display.
    images: std::collections::HashMap<u32, Arc<gpui::RenderImage>>,
}

impl EventEmitter<TerminalViewEvent> for TerminalView {}

impl Focusable for TerminalView {
    /// Where the keyboard goes: the vault being opened, the pending question, the
    /// list of an empty pane, or else the terminal.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if let Some(gate) = &self.gate {
            return gate.focus_handle(cx);
        }
        if let Some(question) = &self.question {
            return question.focus_handle(cx);
        }
        self.chooser
            .as_ref()
            .map_or_else(|| self.focus.clone(), |chooser| chooser.focus_handle(cx))
    }
}

impl TerminalView {
    /// A view of a session, or of nothing when it has not started.
    pub fn new(
        name: String,
        origin: Origin,
        session: Option<Session>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let preferences = cx.global::<Preferences>();
        let history = preferences.settings.history_lines;
        let theme = appearance::theme(window.appearance(), cx);
        let mut terminal = Terminal::new(TerminalSize::new(80, 24), history, theme);
        terminal.set_patterns(preferences.settings.highlight.clone());
        let focus = cx.focus_handle();

        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        // The words highlighted may be changed while a terminal is shown.
        cx.observe_global::<Preferences>(|view, cx| {
            let words = cx.global::<Preferences>().settings.highlight.clone();
            view.terminal.set_patterns(words);
            cx.notify();
        })
        .detach();
        // A password written or a vault locked changes what can be offered.
        cx.observe_global_in::<Secrets>(window, |view, window, cx| {
            view.vault_answers(window, cx);
            view.look_for_prompt(cx);
        })
        .detach();
        cx.on_focus_in(&focus, window, |view, _, cx| {
            cx.emit(TerminalViewEvent::Focused);
            view.report_focus(true, cx);
        })
        .detach();
        cx.on_focus_out(&focus, window, |view, _, _, cx| {
            // A menu goes with the keyboard: it would else wait out of sight.
            view.menu = None;
            view.report_focus(false, cx)
        })
        .detach();

        let reading = session
            .as_ref()
            .map(|session| Self::read(session, window, cx));
        // A program of this computer runs as soon as it started.
        let connected = origin == Origin::Local;

        Self {
            terminal,
            session,
            pending: None,
            unfollowed: None,
            sent_signals: false,
            kept: None,
            origin,
            sensitive: false,
            synchronized: false,
            tab_synchronized: false,
            shared: false,
            connected,
            name,
            title: None,
            commands: Watch::default(),
            unseen: Unseen::default(),
            alert: None,
            focus,
            question: None,
            gate: None,
            propose: None,
            awaiting_vault: None,
            proposed: false,
            started: Instant::now(),
            chooser: None,
            destination: None,
            composing: String::new(),
            menu: None,
            find: None,
            bar_grip: None,
            clicked: None,
            bar_lit: false,
            pointer: None,
            typed: false,
            placement: None,
            wheel: Wheel::default(),
            pressed: None,
            reported: None,
            reading,
            flushing: None,
            summary: None,
            tmux_shared: false,
            files: None,
            transfers: Transfers::default(),
            edits: Edits::default(),
            fill_passwords: false,
            record: None,
            recorder: None,
            hop: None,
            offer: None,
            clipboard_written: false,
            watching_edits: false,
            copied: Vec::new(),
            resizing: Resizing::default(),
            settling: None,
            dragging: None,
            dragged_to: None,
            images: std::collections::HashMap::new(),
        }
    }

    /// Applies what a session says as long as the view lasts.
    fn read(session: &Session, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let events = session.events().clone();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(first) = events.recv().await {
                let Batch {
                    events: batch,
                    more,
                } = gather(first, &events);
                if view
                    .update_in(cx, |view, window, cx| view.receive(batch, window, cx))
                    .is_err()
                {
                    break;
                }
                // Lets the interface draw and take what is typed. What came
                // while the batch was applied counts too: a program that never
                // stops writing would otherwise keep every frame waiting.
                if more || !events.is_empty() {
                    cx.background_executor().timer(PAUSE).await;
                }
            }
        })
    }

    /// Whether the connection waiting to be opened calls for a Kerberos ticket.
    pub fn needs_ticket(&self, directory: &BTreeMap<String, Vec<String>>) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|request| needs_ticket(&request.route, directory))
    }

    /// The connection waiting to be opened.
    pub fn waiting_request(&self) -> Option<SshRequest> {
        self.pending.as_deref().cloned()
    }

    /// Gives up the connection waiting to be opened, saying why. It can still
    /// be asked again.
    pub fn not_connected(&mut self, why: &str, cx: &mut Context<Self>) {
        if self.pending.take().is_none() {
            return;
        }
        let language = cx.global::<Preferences>().language;
        self.announce(why, cx);
        self.note(language.text(Text::PressToReconnect), cx);
        cx.emit(TerminalViewEvent::Changed);
        cx.notify();
    }

    /// Keeps a connection until its turn to open.
    pub fn connect_later(&mut self, request: SshRequest) {
        self.hop = request.route.last().cloned();
        self.kept = Some(Box::new(request.clone()));
        self.pending = Some(Box::new(request));
    }

    /// Whether the session of a server is over and can be opened again.
    pub fn has_ended(&self) -> bool {
        self.kept.is_some() && self.session.is_none() && self.pending.is_none()
    }

    /// Prepares the session that ended to be opened again, and says whether
    /// it is: the window then has it start in its turn, as it does a new one.
    pub fn reconnect(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.has_ended() {
            return false;
        }
        self.pending = self.kept.clone();
        self.connected = false;
        self.typed = false;
        self.files = None;
        self.summary = None;
        self.tmux_shared = false;
        self.offer = None;
        self.terminal.leave_session();
        let language = cx.global::<Preferences>().language;
        self.note(language.text(Text::Reconnecting), cx);
        cx.emit(TerminalViewEvent::Changed);
        cx.notify();
        true
    }

    /// Opens the connection kept, if there is one.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(mut request) = self.pending.take() {
            request.signal_commands = cx
                .global::<Preferences>()
                .settings
                .signals_server_commands();
            self.sent_signals = request.signal_commands;
            self.unfollowed = None;
            self.started = Instant::now();
            let session = connect(*request, self.terminal.size());
            self.reading = Some(Self::read(&session, window, cx));
            self.session = Some(session);
        }
    }

    /// What restarting the application would cut short here.
    pub fn at_stake(&self) -> updates::Pane {
        updates::Pane {
            live: self.is_live(),
            remote: self.origin != Origin::Local,
            typed: self.typed,
        }
    }

    /// What it holds, which decides what may be done with it.
    pub fn holds(&self) -> TerminalPlace {
        TerminalPlace {
            there: true,
            vault_open: false,
            selection: self.terminal.selected_text().is_some(),
            output: self.terminal.has_output(),
            command: self.terminal.command().is_some(),
            shared: self.shared && !self.is_empty_pane(),
            remote: matches!(self.origin, Origin::Remote { .. }),
            ready: self.is_ready(),
            synchronized: self.tab_synchronized.then_some(self.synchronized),
            ended: self.has_ended(),
        }
    }

    /// Makes this view, of nothing, the pane showing a list of what to put there.
    pub fn leave_empty(&mut self, chooser: Entity<ChooserView>) {
        self.chooser = Some(chooser);
    }

    /// The list of this pane, when it holds nothing yet.
    pub fn chooser(&self) -> Option<&Entity<ChooserView>> {
        self.chooser.as_ref()
    }

    /// Whether this pane holds nothing yet.
    pub fn is_empty_pane(&self) -> bool {
        self.chooser.is_some()
    }

    /// Closes the menu of a right click, when the pane moves under it.
    pub fn close_menu(&mut self) {
        self.menu = None;
    }

    /// Whether the session runs in a `tmux` session kept on the server.
    pub fn resumes_tmux(&self) -> bool {
        self.session.is_some()
            && self
                .kept
                .as_ref()
                .is_some_and(|request| request.tmux_session.is_some())
    }

    /// Has the `tmux` session of the server ended when this one is closed, if
    /// no other client uses it.
    pub fn end_tmux_on_close(&self) {
        if let Some(session) = &self.session {
            session.end_tmux_on_close();
        }
    }

    /// Whether a program runs, or is about to.
    pub fn is_live(&self) -> bool {
        self.session.is_some() || self.pending.is_some()
    }

    /// Whether the session waits for an answer of the user.
    pub fn has_question(&self) -> bool {
        self.question.is_some()
    }

    /// Whether what is typed would reach a program: the session is open and
    /// asks nothing.
    pub fn is_ready(&self) -> bool {
        self.connected && self.session.is_some() && self.question.is_none() && self.gate.is_none()
    }

    /// Whether it can take part in synchronized input. The vault being opened
    /// from a prompt does not take it out: its program goes on waiting there. A
    /// connection asking something does, with or without the vault.
    pub fn can_synchronize(&self) -> bool {
        self.connected && self.session.is_some() && self.question.is_none()
    }

    /// The name the session was opened by, whatever its program calls itself.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The width of a cell, once the terminal has been drawn.
    pub fn cell_width(&self) -> Option<f32> {
        self.placement.map(|placement| placement.grid.cell_width)
    }

    /// Title of the tab: the name given by the program, or else of the view.
    pub fn title(&self) -> &str {
        // Shells name the tab after the command they run, which would hide
        // where it runs.
        let program = self.title.as_deref().filter(|_| !self.commands.running());
        program.unwrap_or(&self.name)
    }

    /// Whether the shell signalled a command that has not ended.
    pub fn is_working(&self) -> bool {
        self.commands.running()
    }

    /// Has the destination offered again if the session reaches its shell.
    pub fn remember_once_connected(&mut self, destination: Destination) {
        self.destination = Some(destination);
    }

    /// Writes a message of the application below the output of the program.
    pub fn announce(&mut self, message: &str, cx: &mut Context<Self>) {
        self.print(message, "0;1", cx);
    }

    /// Writes a secondary message of the application in the terminal.
    pub fn note(&mut self, message: &str, cx: &mut Context<Self>) {
        self.print(message, "0;2", cx);
    }

    /// Writes a line of the application in the terminal, with an SGR style. The
    /// message loses anything the terminal would obey.
    fn print(&mut self, message: &str, style: &str, cx: &mut Context<Self>) {
        let message = printable(message);
        let new_line = match self.terminal.cursor() {
            Some(cursor) if cursor.column > 0 => "\r\n",
            _ => "",
        };
        let text = format!("{new_line}\x1b[{style}m{message}\x1b[0m\r\n");
        self.terminal.advance(text.as_bytes());
        cx.notify();
    }

    /// Sends the answer to a question and gives the keyboard back.
    fn reply(&mut self, id: u64, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            session.answer(id, answer);
        }
        self.question = None;
        self.awaiting_vault = None;
        self.propose = None;
        window.focus(&self.focus, cx);
        cx.emit(TerminalViewEvent::Changed);
        cx.notify();
    }

    /// Opens or creates the vault, then lets it answer a question, or sends the
    /// answer typed in `typed`, which is to be kept. Giving up returns to the
    /// question.
    fn open_vault(
        &mut self,
        id: u64,
        typed: Option<Entity<DialogView>>,
        at_once: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gate = cx.new(|cx| VaultGate::new(window, cx));
        self.proposed = at_once;
        if at_once {
            let shown = gate.downgrade().into();
            cx.global_mut::<Secrets>().proposal = Some(shown);
        }
        cx.subscribe_in(&gate, window, move |view, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            view.gate = None;
            view.proposed = false;
            if at_once {
                let secrets = cx.global_mut::<Secrets>();
                secrets.proposal = None;
                if !*done {
                    secrets.declined = Some(Instant::now());
                }
            }
            if *done && at_once {
                view.vault_answers(window, cx);
            } else if *done {
                let answer = typed.as_ref().map_or(Answer::UseVault, |dialog| {
                    dialog.update(cx, |dialog, _| dialog.dialog.answer(Role::Accept))
                });
                view.reply(id, answer, window, cx);
            } else {
                window.focus(&view.focus_handle(cx), cx);
                cx.notify();
            }
        })
        .detach();
        window.focus(&gate.focus_handle(cx), cx);
        self.gate = Some(gate);
        cx.notify();
    }

    /// Shows a question of the session, and sends back the answer.
    fn ask(&mut self, id: u64, question: &Question, window: &mut Window, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let dialog = Dialog::question(language, question);
        // A hidden tab proposes the vault once it is looked at.
        self.propose = question.proposes_vault().then_some(id);
        self.awaiting_vault = self.propose;
        let dialog = cx.new(|cx| DialogView::new(dialog, cx));
        cx.subscribe_in(&dialog, window, move |view, dialog, event, window, cx| {
            let DialogEvent::Chosen(role) = event;
            if *role == Role::Vault {
                view.open_vault(id, None, false, window, cx);
                return;
            }
            // A secret to be kept waits for the vault.
            if dialog.read(cx).dialog.needs_vault(*role) {
                view.open_vault(id, Some(dialog.clone()), false, window, cx);
                return;
            }
            let answer = dialog.update(cx, |dialog, _| dialog.dialog.answer(*role));
            view.reply(id, answer, window, cx);
        })
        .detach();
        // A question of a hidden tab waits there without taking the keyboard.
        if self.focus.is_focused(window) {
            window.focus(&dialog.focus_handle(cx), cx);
        }
        self.question = Some(dialog);
        cx.emit(TerminalViewEvent::Changed);
        cx.notify();
        // The vault may have been opened while this was on its way.
        self.vault_answers(window, cx);
    }

    /// Answers the question waiting for the vault, once it is open, wherever it
    /// was opened from. What was started to be typed is left alone.
    fn vault_answers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = cx.global::<Secrets>().state() == VaultState::Open;
        let waiting = self.awaiting_vault.filter(|_| open);
        let (Some(id), Some(question)) = (waiting, &self.question) else {
            return;
        };
        // A gate the user asked for here goes on its own way.
        if self.gate.is_some() && !self.proposed {
            return;
        }
        let fields = &question.read(cx).dialog.fields;
        if fields.iter().any(|field| !field.input.text().is_empty()) {
            return;
        }
        let had_keyboard = self.focus_handle(cx).contains_focused(window, cx);
        self.gate = None;
        self.proposed = false;
        self.awaiting_vault = None;
        self.propose = None;
        self.question = None;
        if let Some(session) = &self.session {
            session.answer(id, Answer::VaultOpened);
        }
        // The keyboard stays where it is.
        if had_keyboard {
            window.focus(&self.focus, cx);
        }
        cx.emit(TerminalViewEvent::Changed);
        cx.notify();
    }

    /// Proposes the vault for the question now looked at, once, and in one
    /// place at a time.
    fn propose_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let secrets = cx.global::<Secrets>();
        if secrets.proposing() {
            // Whatever comes of that one is for this one too.
            return;
        }
        let given_up = secrets.given_up_since(self.started);
        let closed = secrets.state() == VaultState::Locked;
        let Some(id) = self.propose.take() else {
            return;
        };
        if given_up || !closed || self.question.is_none() || self.gate.is_some() {
            return;
        }
        self.open_vault(id, None, true, window, cx);
    }

    fn receive(&mut self, batch: Vec<SessionEvent>, window: &mut Window, cx: &mut Context<Self>) {
        for event in batch {
            match event {
                SessionEvent::Output(bytes) => {
                    self.record_output(&bytes, cx);
                    let events = self.terminal.advance(&bytes);
                    self.apply(events, cx);
                    if self.unseen.output() {
                        cx.emit(TerminalViewEvent::Unseen);
                    }
                    self.tell_of_commands(cx);
                }
                SessionEvent::Progress(step) => {
                    if step == Progress::Connected {
                        self.connected = true;
                        self.start_recording(cx);
                        self.remember();
                        cx.emit(TerminalViewEvent::Settled);
                    }
                    let language = cx.global::<Preferences>().language;
                    if let Some(message) = language.progress(&step) {
                        self.note(&message, cx);
                    }
                }
                SessionEvent::Question { id, question } => self.ask(id, &question, window, cx),
                SessionEvent::Summary { found, asked } => {
                    let language = cx.global::<Preferences>().language;
                    // Unasked, a server that gives none changes nothing.
                    if let Some(said) = summary::banner(language, found.as_ref(), asked) {
                        self.summary = Some(said);
                    }
                }
                SessionEvent::TmuxShared => self.tmux_shared = true,
                SessionEvent::Folder { folder, found } => {
                    if let Some(files) = &mut self.files {
                        files.told(&folder, found);
                    }
                }
                SessionEvent::Transfer { id, news } => self.transfer_told(id, news, cx),
                SessionEvent::Closed(end) => {
                    // What was being transferred stays listed, as cut short.
                    let cut = self.transfers.busy();
                    self.transfers.session_ended();
                    self.end_edits();
                    if let Some((recorder, _)) = self.recorder.take() {
                        let _ = recorder.finish();
                    }
                    self.session = None;
                    // Nothing runs any more.
                    self.commands = Watch::default();
                    self.gate = None;
                    if self.question.take().is_some() && self.focus.contains_focused(window, cx) {
                        window.focus(&self.focus, cx);
                    }
                    cx.emit(TerminalViewEvent::Settled);
                    cx.emit(TerminalViewEvent::Changed);
                    // A failure, unless the user gave up.
                    let failed = matches!(&end,
                        SessionEnd::Failed(error) if *error != SshError::Cancelled);
                    if let SessionEnd::Failed(error) = &end
                        && failed
                    {
                        logbook::note(&Event::session_failed(error));
                    }
                    if end.closes_tab(self.typed) && !cut {
                        cx.emit(TerminalViewEvent::Finished);
                    } else {
                        let language = cx.global::<Preferences>().language;
                        self.announce(&language.session_ended(&end), cx);
                        if failed && self.origin != Origin::Local {
                            self.note(language.text(Text::DiagnosisOffered), cx);
                        }
                        if self.has_ended() {
                            self.note(language.text(Text::PressToReconnect), cx);
                        }
                        // Nothing will be typed any more.
                        self.terminal.advance(b"\x1b[?25l");
                    }
                }
            }
        }
        self.look_for_prompt(cx);
        self.schedule_flush(cx);
        cx.notify();
    }

    /// The secret the vault holds for what asks, when it is open.
    fn kept_for(&self, asker: Asker, cx: &App) -> Option<Secret> {
        let (_, secret) = self.kept_entry(asker, cx)?;
        Some(secret)
    }

    /// The first secret of the vault that answers this prompt, and what it is.
    fn kept_entry(&self, asker: Asker, cx: &App) -> Option<(SecretId, Secret)> {
        let ids = password_prompt::secret_ids(asker, self.hop.as_ref()?);
        cx.global::<Secrets>().vault.with(|vault| {
            ids.into_iter()
                .find_map(|id| vault.secret(&id).map(|secret| (id, secret)))
        })
    }

    /// The password prompt the cursor ends, whether or not it may be filled.
    fn prompt_asked(&self) -> Option<Asker> {
        let cursor = self.terminal.cursor()?;
        if self.terminal.scrolled_back() > 0 {
            return None;
        }
        let text = self.terminal.cursor_line()?;
        // Nothing typed after the prompt.
        (cursor.column >= text.trim_end().chars().count())
            .then(|| password_prompt::recognise(&text))?
    }

    /// Says whether the prompts of this session are filled.
    pub fn set_fill_passwords(&mut self, fill: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.fill_passwords, fill) == fill {
            return;
        }
        if fill {
            self.look_for_prompt(cx);
        } else {
            self.offer = None;
        }
        cx.notify();
    }

    /// Whether the program waits at the prompt of `sudo` or `su`.
    pub fn at_password_prompt(&self) -> bool {
        self.prompt_asked().is_some()
    }

    /// Sees whether the line the cursor ends is the prompt of `sudo` or `su`,
    /// and the vault has the password to offer at it. Only the user gives it.
    fn look_for_prompt(&mut self, cx: &mut Context<Self>) {
        if !self.fill_passwords || !self.connected || self.session.is_none() {
            return;
        }
        let offer = self.prompt_asked().and_then(|asker| {
            let vault = cx.global::<Secrets>().state();
            password_prompt::offer(asker, vault, self.kept_for(asker, cx).is_some())
        });
        if self.offer != offer {
            self.offer = offer;
            cx.notify();
        }
    }

    /// Does what the line over the terminal proposes, which the user validated.
    fn accept_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.offer {
            Some(Offer::Fill(_)) if self.synchronized => cx.emit(TerminalViewEvent::FillEach),
            Some(Offer::Fill(_)) => self.fill_password(cx),
            Some(Offer::Unlock(_)) => self.unlock_for_prompt(window, cx),
            Some(Offer::Missing(Asker::Sudo)) => {
                if let Some(hop) = &self.hop {
                    cx.emit(TerminalViewEvent::AddSudoPassword(hop.user.clone()));
                }
            }
            Some(Offer::Missing(Asker::Su)) | None => {}
        }
    }

    /// Asks for the master password, at a prompt the vault may answer. Nothing
    /// is sent: the password found is then offered like any other.
    fn unlock_for_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.gate.is_some() {
            return;
        }
        let gate = cx.new(|cx| VaultGate::new(window, cx));
        cx.subscribe_in(&gate, window, |view, _, event, window, cx| {
            let GateEvent::Closed { done } = event;
            view.gate = None;
            window.focus(&view.focus_handle(cx), cx);
            if *done {
                view.look_for_prompt(cx);
                // Other terminals waiting at a prompt look again too.
                cx.update_global(|_: &mut Secrets, _| {});
            }
            cx.notify();
        })
        .detach();
        window.focus(&gate.focus_handle(cx), cx);
        self.gate = Some(gate);
        cx.notify();
    }

    /// What the line over this terminal proposes.
    pub fn offered(&self) -> Option<Offer> {
        self.offer
    }

    /// Gives the password the prompt asks for, which the user validated.
    pub fn fill_password(&mut self, cx: &mut Context<Self>) {
        let Some(Offer::Fill(asker)) = self.offer.take() else {
            return;
        };
        if let Some(secret) = self.kept_for(asker, cx) {
            let mut line = secret.expose().as_bytes().to_vec();
            line.push(b'\r');
            self.send(line);
        }
        cx.notify();
    }

    /// The line under the terminal about the password a prompt asks for.
    fn fill_line(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let offer = self.offer?;
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let key = if cfg!(target_os = "macos") {
            "⌘↩"
        } else {
            "Ctrl+↩"
        };
        let (mut said, button) = match offer {
            Offer::Fill(asker) => {
                let (kept, _) = self.kept_entry(asker, cx)?;
                let said = language.password_offer(asker, &kept, key);
                (said, Some(Text::FillButton))
            }
            Offer::Unlock(asker) => (language.locked_offer(asker, key), Some(Text::Unlock)),
            Offer::Missing(asker) => {
                let hop = self.hop.as_ref()?;
                let account = match asker {
                    Asker::Sudo => hop.account(),
                    Asker::Su => format!("root@{}", hop.address),
                };
                let button = (asker == Asker::Sudo).then_some(Text::AddPassword);
                (language.nothing_kept(asker, &account), button)
            }
        };
        if self.synchronized && matches!(offer, Offer::Fill(_)) {
            said = format!("{said} {}", language.text(Text::FillEachPane));
        }
        let (background, text) = theme.banner();
        let button = button.map(|label| {
            div()
                .id("fill-password")
                .flex_none()
                .px_2()
                .rounded_sm()
                .border_1()
                .border_color(appearance::colour(text))
                .child(SharedString::from(language.text(label)))
                .on_click(cx.listener(|view, _, window, cx| view.accept_offer(window, cx)))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .mx(px(-4.0))
                .mt(px(4.0))
                .px_3()
                .py_1()
                .bg(appearance::colour(background))
                .text_color(appearance::colour(text))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::BOLD)
                .on_any_mouse_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(div().flex_1().min_w_0().child(SharedString::from(said)))
                .children(button)
                .into_any_element(),
        )
    }

    /// Keeps the destination of the session, to offer it again.
    fn remember(&mut self) {
        let destination = self.destination.take();
        if let (Some(destination), Some(file)) = (destination, preferences::recent_file()) {
            // Only a suggestion is lost when it cannot be written.
            let _ = recent::record(&file, destination);
        }
    }

    /// Shows an update the program leaves unfinished for too long.
    fn schedule_flush(&mut self, cx: &mut Context<Self>) {
        self.flushing = self.terminal.pending_update().map(|deadline| {
            let delay = deadline.saturating_duration_since(Instant::now());
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(delay).await;
                let _ = view.update(cx, |view, cx| {
                    let events = view.terminal.flush_pending_update();
                    view.apply(events, cx);
                    cx.notify();
                });
            })
        });
    }

    /// Begins writing the output to a file, when the server asks for it. The
    /// user is told, and told of the file.
    fn start_recording(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.record else {
            return;
        };
        let language = cx.global::<Preferences>().language;
        let Some(folder) = preferences::folder().map(|folder| folder.join("recordings")) else {
            return;
        };
        let size = self.terminal.size();
        let size = recording::Size {
            columns: size.columns,
            rows: size.rows,
        };
        match recording::open(&folder, &self.name, kind, size, SystemTime::now()) {
            Ok((recorder, path)) => {
                let file = path.display().to_string();
                self.recorder = Some((recorder, Instant::now()));
                self.note(&language.recording_to(&file), cx);
            }
            Err(error) => {
                self.note(&language.recording_stopped(&error.to_string()), cx);
            }
        }
    }

    /// Writes what the program wrote, when recording. A recording that fails or
    /// is full stops, and says so.
    fn record_output(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        let Some((recorder, began)) = &mut self.recorder else {
            return;
        };
        let stopped = match recorder.output(bytes, began.elapsed()) {
            Ok(recording::Status::Recording) => return,
            Ok(recording::Status::Full) => "size limit".to_owned(),
            Err(error) => error.to_string(),
        };
        self.recorder = None;
        let language = cx.global::<Preferences>().language;
        self.note(&language.recording_stopped(&stopped), cx);
    }

    /// Tells the user that a long command ended, when they asked for it and
    /// the application is not in front.
    fn tell_of_commands(&mut self, cx: &mut Context<Self>) {
        let marks = self.terminal.take_marks();
        let preferences = cx.global::<Preferences>();
        let server = matches!(self.origin, Origin::Remote { .. });
        let after = preferences.settings.notify_after(server);
        let language = preferences.language;
        let ran = self.commands.running();
        // A command is followed to show it running, even when no end is told.
        let long = after.map_or(Duration::MAX, Duration::from_secs);
        let finished = self.commands.feed(&marks, Instant::now(), long);
        if ran != self.commands.running() {
            cx.emit(TerminalViewEvent::Unseen);
        }
        let Some(finished) = finished else {
            return;
        };
        if self.unseen.ended(finished.status) {
            cx.emit(TerminalViewEvent::Unseen);
        }
        if cx.active_window().is_none() {
            sgkterm_macos::notice::attention(preferences::EDITION.identifier());
            sgkterm_macos::notice::show_about(
                cx.entity_id().as_u64(),
                &self.name,
                &language.command_finished(&finished),
            );
        }
    }

    fn apply(&mut self, events: Vec<TerminalEvent>, cx: &mut Context<Self>) {
        for event in events {
            match event {
                TerminalEvent::Reply(bytes) => self.send(bytes),
                TerminalEvent::Title(title) => {
                    self.title = title;
                    cx.emit(TerminalViewEvent::Changed);
                }
                TerminalEvent::CopyToClipboard(text) => {
                    // Said until the user types here, seen or not meanwhile.
                    self.clipboard_written = true;
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                TerminalEvent::Bell => {}
            }
        }
    }

    fn send(&self, bytes: Vec<u8>) {
        if let Some(session) = &self.session {
            session.write(bytes);
        }
    }

    /// Sends what the user typed or pasted, showing the live screen again.
    fn send_input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.typed = true;
        self.unfollowed = None;
        self.clipboard_written = false;
        self.menu = None;
        self.terminal.clear_selection();
        self.terminal.scroll_to_bottom();
        self.send(bytes);
        cx.notify();
    }

    /// Sends what was typed, here or in a synchronized pane, as the program of
    /// this terminal expects it.
    pub fn deliver(&mut self, typed: &Typed, cx: &mut Context<Self>) {
        let option_as_meta = cx.global::<Preferences>().settings.alt_is_meta();
        if let Some(bytes) = typed.bytes(&self.terminal.mode(), option_as_meta) {
            // Something was typed at this prompt, perhaps from another pane: a
            // password filled now would be added to it.
            self.offer = None;
            self.send_input(bytes, cx);
        }
    }

    /// The lines of a paste this terminal would run before they are read.
    pub fn runs_unread(&self, typed: &Typed) -> Option<usize> {
        typed.runs_unread(&self.terminal.mode())
    }

    /// Takes what the user typed or pasted, to this terminal alone unless it is
    /// synchronized with others.
    fn input(&mut self, typed: Typed, cx: &mut Context<Self>) {
        // Nothing runs to take it: a key, or a text, opens the session again.
        // What is pasted is not lost to a key it was not.
        if self.has_ended() && !matches!(typed, Typed::Paste(_)) {
            cx.emit(TerminalViewEvent::Reconnect);
            return;
        }
        if self.synchronized || self.runs_unread(&typed).is_some() {
            self.menu = None;
            cx.emit(TerminalViewEvent::Typed(typed));
        } else {
            self.deliver(&typed, cx);
        }
    }

    fn report_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if let Some(report) = encode_focus(focused, &self.terminal.mode()) {
            self.send(report.to_vec());
        }
        cx.notify();
    }

    /// Records where the terminal is drawn and resizes it to fit, once the
    /// window stops changing its size.
    pub fn place(&mut self, placement: Placement, cx: &mut Context<Self>) {
        self.placement = Some(placement);
        // From the size of a cell, a picture knows how many it takes.
        self.terminal
            .set_cell_pixels(placement.grid.cell_width, appearance::line_height(cx));
        let size = TerminalSize::new(placement.grid.columns, placement.grid.rows);
        match self.resizing.ask(size, Instant::now()) {
            Some(size) => self.take_size(size),
            None => self.await_size(cx),
        }
    }

    /// The pictures on a screen, made for the display. Those no longer in view
    /// are given back, to be dropped by the caller.
    pub fn images_for(
        &mut self,
        screen: &sgkterm_core::terminal::Screen,
    ) -> (
        std::collections::HashMap<u32, Arc<gpui::RenderImage>>,
        Vec<Arc<gpui::RenderImage>>,
    ) {
        let slices = screen.rows.iter().flat_map(|row| &row.pictures);
        let mut seen = std::collections::HashSet::new();
        for slice in slices {
            let picture = &slice.picture;
            seen.insert(picture.id);
            if self.images.contains_key(&picture.id) {
                continue;
            }
            // GPUI draws what is in blue, green, red, alpha order.
            let mut pixels = picture.rgba.clone();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            let Some(buffer) = image::RgbaImage::from_raw(picture.width, picture.height, pixels)
            else {
                continue;
            };
            let frame = image::Frame::new(buffer);
            self.images
                .insert(picture.id, Arc::new(gpui::RenderImage::new(vec![frame])));
        }
        let gone: Vec<u32> = self
            .images
            .keys()
            .filter(|id| !seen.contains(id))
            .copied()
            .collect();
        let dropped = gone
            .into_iter()
            .filter_map(|id| self.images.remove(&id))
            .collect();
        (self.images.clone(), dropped)
    }

    /// Has the size waiting taken once it has held long enough.
    fn await_size(&mut self, cx: &mut Context<Self>) {
        let Some(wait) = self.resizing.wait(Instant::now()) else {
            return;
        };
        self.settling = Some(cx.spawn(async move |view, cx| {
            cx.background_executor().timer(wait).await;
            // A view that is gone takes no size.
            let _ = view.update(cx, |view, cx| match view.resizing.due(Instant::now()) {
                Some(size) => {
                    view.take_size(size);
                    cx.notify();
                }
                None => view.await_size(cx),
            });
        }));
    }

    /// Asks the server what its machine is.
    pub fn summarize(&self) {
        if let Some(session) = &self.session {
            session.summarize();
        }
    }

    /// The files of the server, once asked for.
    pub fn files(&self) -> Option<&FileList> {
        self.files.as_ref()
    }

    /// The button of the panel going where the shell says it is.
    pub fn folder_button(&self, language: Language) -> file_list::TerminalButton {
        file_list::terminal_button(&self.terminal.folder(), language)
    }

    /// The line saying under which account the terminal and the files are.
    pub fn account_line(&self, language: Language) -> Option<file_list::AccountLine> {
        file_list::account_line(&self.terminal.accounts(), language)
    }

    /// What this pane is, as far as its files are concerned.
    pub fn files_pane(&self) -> file_list::Pane {
        file_list::Pane {
            remote: self.origin != Origin::Local,
            connected: self.connected,
            over: self.session.is_none() && self.pending.is_none(),
        }
    }

    /// Asks the server for its files, when it can be and was not yet.
    pub fn browse_files(&mut self, cx: &mut Context<Self>) {
        let stands = file_list::standing(Some(self.files_pane()), self.files.is_some());
        let Some(session) = &self.session else {
            return;
        };
        if stands == Standing::Offered {
            let (files, folder) = FileList::new();
            session.list_folder(folder);
            self.files = Some(files);
            cx.notify();
        }
    }

    /// Does something to the list of files, then asks the server for the folder
    /// that wants.
    pub fn with_files(
        &mut self,
        act: impl FnOnce(&mut FileList) -> Option<Vec<u8>>,
        cx: &mut Context<Self>,
    ) {
        let (Some(files), Some(session)) = (&mut self.files, &self.session) else {
            return;
        };
        if let Some(folder) = act(files) {
            session.list_folder(folder);
        }
        cx.notify();
    }

    /// Remembers what is chosen of the server, to paste copies of it.
    pub fn copy_chosen(&mut self, cx: &mut Context<Self>) {
        let chosen = self
            .files
            .as_ref()
            .map(FileList::selection)
            .unwrap_or_default();
        if !chosen.is_empty() {
            self.copied = chosen
                .into_iter()
                .map(|one| (one.path, one.kind == Kind::Folder))
                .collect();
            cx.notify();
        }
    }

    /// Whether something copied may be pasted in the folder shown.
    pub fn can_paste(&self) -> bool {
        !self.copied.is_empty() && self.can_receive_files()
    }

    /// Copies what was copied into the folder shown, on the same server.
    pub fn paste_here(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self
            .files
            .as_ref()
            .and_then(FileList::folder)
            .map(<[u8]>::to_vec)
        else {
            return;
        };
        let copied = self.copied.clone();
        self.with_transfers(
            |transfers| {
                for (from, is_a_folder) in copied {
                    transfers.copy_on_server(from, &folder, is_a_folder);
                }
            },
            cx,
        );
    }

    /// Whether files dropped on the panel would be sent: a folder is shown.
    pub fn can_receive_files(&self) -> bool {
        self.session.is_some()
            && self
                .files
                .as_ref()
                .is_some_and(|files| files.folder().is_some())
    }

    /// Sends files and folders of this disk, chosen or dropped, into the folder
    /// shown.
    pub fn send_paths(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let Some(folder) = self
            .files
            .as_ref()
            .and_then(FileList::folder)
            .map(<[u8]>::to_vec)
        else {
            return;
        };
        self.with_transfers(|transfers| transfers.send_paths(paths, &folder), cx);
    }

    /// The files fetched from the server and sent to it.
    pub fn transfers(&self) -> &Transfers {
        &self.transfers
    }

    /// Whether closing the terminal would cut a transfer short.
    pub fn is_transferring(&self) -> bool {
        self.session.is_some() && self.transfers.busy()
    }

    /// Does something to the transfers, then has the session carry what waits.
    pub fn with_transfers(&mut self, act: impl FnOnce(&mut Transfers), cx: &mut Context<Self>) {
        act(&mut self.transfers);
        self.carry_transfers();
        cx.notify();
    }

    /// Stops a transfer.
    pub fn stop_transfer(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.transfers.stop(id)
            && let Some(session) = &self.session
        {
            session.stop_transfer(id);
        }
        self.carry_transfers();
        cx.notify();
    }

    /// Asks the session for the next transfer, when none runs.
    fn carry_transfers(&mut self) {
        let Some(session) = &self.session else {
            return;
        };
        if let Some(order) = self.transfers.start() {
            // A file fetched is one come from elsewhere.
            let mark: Marker = Arc::new(|file: &File| sgkterm_macos::quarantine(file));
            session.transfer(order, mark);
        }
    }

    /// Opens a file of the server to edit it: it is fetched into a folder of
    /// its own, opened by the system, and written back when saved.
    pub fn edit_file(&mut self, remote: Vec<u8>, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        let Ok(folder) = editing::new_folder() else {
            self.note(language.text(Text::EditNoFolder), cx);
            return;
        };
        self.edits.begin(&mut self.transfers, remote, folder);
        self.carry_transfers();
        self.watch_edits(cx);
        cx.notify();
    }

    /// Looks at the files edited now and then, while there are some.
    fn watch_edits(&mut self, cx: &mut Context<Self>) {
        if self.watching_edits {
            return;
        }
        self.watching_edits = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EDIT_POLL).await;
                let more = this
                    .update(cx, |view, cx| {
                        let events = view.edits.poll(&mut view.transfers, &editing::stamp);
                        view.carry_transfers();
                        view.edited(events, cx);
                        view.watching_edits = !view.edits.is_empty();
                        view.watching_edits
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        })
        .detach();
    }

    /// Does what the interface owes to what happened to the files edited.
    fn edited(&mut self, events: Vec<EditEvent>, cx: &mut Context<Self>) {
        let language = cx.global::<Preferences>().language;
        for event in events {
            match event {
                EditEvent::Ready { local, .. } => cx.open_with_system(&local),
                EditEvent::Failed { folder, .. } => {
                    editing::end(&folder, false);
                    self.note(language.text(Text::EditNotFetched), cx);
                }
                EditEvent::AskWay { edit } => {
                    let name = self.edits.name(edit).unwrap_or_default();
                    cx.emit(TerminalViewEvent::AskEditWay { edit, name });
                }
                EditEvent::Saved { edit } => {
                    let name = self.edits.name(edit).unwrap_or_default();
                    self.note(&language.edit_saved(&name), cx);
                }
                EditEvent::NotSaved { edit } => {
                    let name = self.edits.name(edit).unwrap_or_default();
                    self.note(&language.edit_not_saved(&name), cx);
                }
            }
        }
        cx.notify();
    }

    /// Takes the way chosen to write an edited file back, none to give up.
    pub fn choose_edit_way(&mut self, edit: u64, way: Option<Way>, cx: &mut Context<Self>) {
        self.edits.choose_way(edit, way, &mut self.transfers);
        self.carry_transfers();
        cx.notify();
    }

    /// Ends the edits: their folders go, but where a save never arrived.
    fn end_edits(&mut self) {
        for edit in self.edits.ids() {
            let ended = self.edits.finish(edit, &editing::stamp);
            editing::end(&ended.folder, ended.keep);
        }
    }

    fn transfer_told(&mut self, id: u64, news: News, cx: &mut Context<Self>) {
        let events = self.edits.told(id, &news, &editing::stamp);
        self.edited(events, cx);
        // A folder shown that a sending changed is read anew.
        if let Some(folder) = self.transfers.told(id, news)
            && let Some(files) = &mut self.files
            && let Some(asked) = files.changed(&folder)
            && let Some(session) = &self.session
        {
            session.list_folder(asked);
        }
        self.carry_transfers();
    }

    /// The line above the terminal saying what the machine is, until closed.
    fn summary_line(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let mut said = self.summary.clone().unwrap_or_default();
        if self.tmux_shared {
            said.push(language.text(Text::TmuxShared).to_owned());
        }
        if said.is_empty() {
            return None;
        }
        let parts: Vec<_> = said
            .into_iter()
            .map(|part| div().child(SharedString::from(part)))
            .collect();
        let close = side_view::button(
            "close-summary",
            Icon::Close,
            language.text(Text::Close).to_owned(),
            false,
            theme,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.summary = None;
            view.tmux_shared = false;
            cx.notify();
        }));
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                // Across the whole pane, over its margins.
                .mx(px(-4.0))
                .mt(px(-4.0))
                .mb(px(4.0))
                .pl_2()
                .pr_1()
                .bg(appearance::colour(theme.chrome))
                .text_color(appearance::colour(theme.muted()))
                .text_size(px(11.0))
                // The terminal underneath takes no selection from it.
                .on_any_mouse_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .flex_1()
                        .min_w_0()
                        .gap_x_3()
                        .py_1()
                        .children(parts),
                )
                .child(close)
                .into_any_element(),
        )
    }

    /// Gives the screen and the program their size, together.
    fn take_size(&mut self, size: TerminalSize) {
        if size != self.terminal.size() {
            self.terminal.resize(size);
            if let Some(session) = &self.session {
                session.resize(size);
            }
        }
    }

    /// Bounds of the cursor cell, where the input method shows its choices.
    fn cursor_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let placement = self.placement?;
        let cursor = self.terminal.cursor()?;
        let cell = gpui::size(
            px(placement.grid.cell_width),
            px(appearance::line_height(cx)),
        );
        let origin = placement.bounds.origin
            + gpui::point(
                cell.width * cursor.column as f32,
                cell.height * cursor.row as f32,
            );
        Some(Bounds::new(origin, cell))
    }

    fn cell_at(&self, position: Point<Pixels>) -> Option<CellPoint> {
        let placement = self.placement?;
        let offset = position - placement.bounds.origin;
        // While a new size waits, the screen may hold fewer cells than fit.
        let mut grid = placement.grid;
        let size = self.terminal.size();
        grid.columns = grid.columns.min(size.columns);
        grid.rows = grid.rows.min(size.rows);
        Some(grid.cell_at(f32::from(offset.x), f32::from(offset.y)))
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
            if event.keystroke.key == "escape" {
                cx.stop_propagation();
                return;
            }
        }
        // Keys of an unfinished composition belong to the input method, and those
        // typed in a question or in the search bar to them.
        let elsewhere = self.question.is_some() || !self.focus.is_focused(window);
        if !self.composing.is_empty() || elsewhere {
            return;
        }
        // The kept password goes only on the user's word: this key or the
        // button. Any other key is the user typing it, or something else.
        if self.offer.is_some() {
            let stroke = &event.keystroke;
            let proposes = !matches!(self.offer, Some(Offer::Missing(_)));
            if proposes && stroke.key == "enter" && stroke.modifiers.secondary(cx) {
                self.accept_offer(window, cx);
                cx.stop_propagation();
                return;
            }
            self.offer = None;
            cx.notify();
        }
        let Some(press) = keys::key_press(&event.keystroke) else {
            return;
        };
        let option_as_meta = cx.global::<Preferences>().settings.alt_is_meta();
        // Whether a key types anything does not depend on the mode.
        let typed = Typed::Key(press);
        if typed.bytes(&self.terminal.mode(), option_as_meta).is_some() {
            // A shortcut is no key to open a session again with.
            let modifiers = event.keystroke.modifiers;
            if self.has_ended() && (modifiers.platform || modifiers.control) {
                return;
            }
            self.input(typed, cx);
            cx.stop_propagation();
        }
    }

    /// Whether the program, rather than the selection, receives the mouse.
    fn program_has_mouse(&self, shift: bool) -> bool {
        !shift && self.terminal.mode().mouse != MouseTracking::Off
    }

    fn report_mouse(
        &mut self,
        action: MouseAction,
        button: Button,
        point: CellPoint,
        modifiers: gpui::Modifiers,
    ) {
        let event = MouseEvent {
            action,
            button,
            column: point.column,
            row: point.row,
            modifiers: keys::modifiers(modifiers),
        };
        self.reported = Some((point.column, point.row));
        if let Some(bytes) = encode_mouse(event, &self.terminal.mode()) {
            self.send(bytes);
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A pending question keeps the keyboard of its pane.
        window.focus(&self.focus_handle(cx), cx);
        // A click beside an open menu only closes it.
        if self.menu.take().is_some() {
            cx.notify();
            if event.button == MouseButton::Left {
                return;
            }
        }
        if event.button == MouseButton::Left && self.seize_bar(event.position, cx) {
            return;
        }
        let Some(point) = self.cell_at(event.position) else {
            return;
        };
        let Some(button) = button(event.button) else {
            return;
        };
        // A link is opened whatever the program does with the mouse.
        if button == Button::Left
            && asks_for_links(event.modifiers)
            && let Some(address) = self.terminal.link_at(point)
        {
            if address.openable {
                cx.open_url(&address.shown);
            }
            return;
        }
        let mouse_is_ours = !self.program_has_mouse(event.modifiers.shift);
        // Three clicks with the key of links: what a command wrote.
        if button == Button::Left
            && mouse_is_ours
            && event.click_count == 3
            && asks_for_links(event.modifiers)
            && self.terminal.select_output_at(point)
        {
            self.pressed = None;
            if let Some(text) = self.terminal.selected_text() {
                offer_selection(text, cx);
            }
            cx.notify();
            return;
        }
        // A plain click, when the button comes up where it went down.
        self.clicked = (button == Button::Left
            && mouse_is_ours
            && event.click_count == 1
            && !event.modifiers.modified())
        .then_some(point);
        if self.program_has_mouse(event.modifiers.shift) {
            self.pressed = Some(button);
            self.report_mouse(MouseAction::Press, button, point, event.modifiers);
        } else if button == Button::Left {
            self.pressed = Some(button);
            let kind = match event.click_count {
                2 => SelectionKind::Word,
                3.. => SelectionKind::Line,
                _ => SelectionKind::Characters,
            };
            self.terminal.start_selection(point, kind);
            cx.notify();
        } else if button == Button::Right {
            self.menu = Some(event.position);
            cx.notify();
        } else if button == Button::Middle
            && let Some(text) = {
                let current = self.terminal.selected_text();
                for_middle_button(current, cx)
            }
        {
            self.input(Typed::Paste(text), cx);
        }
    }

    /// Underlines the link under the pointer while the user asks for links.
    fn look_for_link(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        let point = self
            .pointer
            .filter(|_| asks_for_links(modifiers))
            .and_then(|position| self.cell_at(position));
        let before = self.terminal.hovered_link();
        self.terminal.hover(point);
        if self.terminal.hovered_link() != before {
            cx.notify();
        }
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.look_for_link(event.modifiers, cx);
    }

    fn pointer_over(&mut self, over: &bool, window: &mut Window, cx: &mut Context<Self>) {
        if !over {
            self.pointer = None;
            self.look_for_link(window.modifiers(), cx);
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.pointer = Some(event.position);
        self.look_for_link(event.modifiers, cx);
        // The button may have been released outside the window.
        if event.pressed_button.is_none() && self.bar_grip.take().is_some() {
            cx.notify();
        }
        if self.holds_bar() {
            return self.drag_bar(event.position, cx);
        }
        // Drawn stronger under the pointer.
        if self.bar_is_sought() != self.bar_lit {
            self.bar_lit = !self.bar_lit;
            cx.notify();
        }
        let Some(point) = self.cell_at(event.position) else {
            return;
        };
        // The button may have been released outside the window.
        if event.pressed_button.is_none() {
            self.pressed = None;
        }
        if self.program_has_mouse(event.modifiers.shift) {
            if self.reported != Some((point.column, point.row)) {
                let held = self.pressed.unwrap_or(Button::None);
                self.report_mouse(MouseAction::Move, held, point, event.modifiers);
            }
        } else if self.pressed == Some(Button::Left) {
            self.terminal.extend_selection(point);
            cx.notify();
        }
    }

    /// Whether the pointer is drawing a selection.
    pub(crate) fn is_selecting(&self) -> bool {
        self.pressed == Some(Button::Left) && self.terminal.mode().mouse == MouseTracking::Off
    }

    /// Follows the pointer of a selection, over the screen or beyond it, where
    /// the history scrolls for as long as it stays.
    pub(crate) fn drag_selection(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.dragged_to = Some(position);
        let Some(point) = self.cell_at(position) else {
            return;
        };
        self.terminal.extend_selection(point);
        cx.notify();
        if self.dragging.is_none() && self.drag_lines() != 0 {
            self.dragging = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(DRAG_TICK).await;
                    let goes_on = view.update(cx, |view, cx| view.scroll_dragged(cx));
                    if !matches!(goes_on, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    /// Lines the pointer of a selection asks to scroll by.
    fn drag_lines(&self) -> i32 {
        let (Some(placement), Some(position)) = (self.placement, self.dragged_to) else {
            return 0;
        };
        let mut grid = placement.grid;
        grid.rows = grid.rows.min(self.terminal.size().rows);
        grid.drag_scroll(f32::from(position.y - placement.bounds.origin.y))
    }

    /// One tick of that scroll; false once there is nothing more to scroll for.
    fn scroll_dragged(&mut self, cx: &mut Context<Self>) -> bool {
        let lines = self.drag_lines();
        let point = self.dragged_to.and_then(|position| self.cell_at(position));
        let (true, Some(point)) = (lines != 0 && self.is_selecting(), point) else {
            self.dragging = None;
            return false;
        };
        self.terminal.scroll(lines);
        self.terminal.extend_selection(point);
        cx.notify();
        true
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && self.bar_grip.take().is_some() {
            cx.notify();
            return;
        }
        let held = self.pressed.take();
        if held == Some(Button::Left)
            && !self.program_has_mouse(event.modifiers.shift)
            && let Some(text) = self.terminal.selected_text()
        {
            offer_selection(text, cx);
        }
        // In the command being typed, a click takes the cursor there.
        if let Some(clicked) = self.clicked.take()
            && self.cell_at(event.position) == Some(clicked)
            && self.terminal.selected_text().is_none()
            && let Some(moves) = self.terminal.cursor_moves(clicked)
        {
            self.send(moves);
        }
        if let (Some(held), Some(point)) = (held, self.cell_at(event.position))
            && self.program_has_mouse(event.modifiers.shift)
        {
            self.report_mouse(MouseAction::Release, held, point, event.modifiers);
        }
    }

    fn scroll_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let height = appearance::line_height(cx);
        let distance = event.delta.pixel_delta(px(height)).y;
        let lines = self.wheel.lines(f32::from(distance), height);
        let Some(point) = self.cell_at(event.position) else {
            return;
        };
        if lines == 0 {
            return;
        }
        let mode = self.terminal.mode();
        if self.program_has_mouse(event.modifiers.shift) {
            let button = if lines > 0 {
                Button::WheelUp
            } else {
                Button::WheelDown
            };
            for _ in 0..lines.unsigned_abs() {
                self.report_mouse(MouseAction::Press, button, point, event.modifiers);
            }
        } else if let Some(bytes) = encode_wheel_as_keys(lines, &mode) {
            self.send(bytes);
        } else {
            self.terminal.scroll(lines);
            // A selection held while the wheel turns follows what comes in sight.
            if self.is_selecting() {
                self.terminal.extend_selection(point);
            }
            cx.notify();
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.terminal.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste_clipboard(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.input(Typed::Paste(text), cx);
        }
    }
}

/// What was selected last in a terminal of the application, for the middle
/// button to paste, and what the clipboard held then.
#[derive(Default)]
struct Selected {
    text: Option<String>,
    clipboard: Option<String>,
}

impl gpui::Global for Selected {}

/// Keeps what is selected when the button is released: selecting alone copies,
/// as in most terminals.
fn offer_selection(text: String, cx: &mut Context<TerminalView>) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    cx.write_to_primary(ClipboardItem::new_string(text.clone()));
    let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
    cx.set_global(Selected {
        text: Some(text),
        clipboard,
    });
}

/// What the middle button pastes.
fn for_middle_button(current: Option<String>, cx: &mut Context<TerminalView>) -> Option<String> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    let desktop = cx.read_from_primary().and_then(|item| item.text());
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let desktop = None;
    let kept = cx.try_global::<Selected>();
    let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
    middle_paste(
        current,
        desktop.or_else(|| kept.and_then(|kept| kept.text.clone())),
        kept.and_then(|kept| kept.clipboard.clone()),
        clipboard,
    )
}

/// What the middle button pastes: the selection in sight; else, once nothing is
/// selected, the clipboard if something was copied since the last selection;
/// else the last selection; else the clipboard.
fn middle_paste(
    current: Option<String>,
    last: Option<String>,
    clipboard_then: Option<String>,
    clipboard: Option<String>,
) -> Option<String> {
    if current.is_some() {
        return current;
    }
    let copied_since = clipboard.is_some() && clipboard != clipboard_then;
    if copied_since {
        return clipboard;
    }
    last.or(clipboard)
}

/// Whether the modifier that opens links is held: Command on macOS, Control
/// elsewhere.
fn asks_for_links(modifiers: Modifiers) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.platform
    } else {
        modifiers.control
    }
}

impl TerminalView {
    /// Opens the search bar, or goes back to it.
    fn open_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if self.question.is_some() {
            return;
        }
        self.menu = None;
        let find = self.find.get_or_insert_with(|| {
            let find = cx.new(FindView::new);
            cx.subscribe_in(&find, window, Self::find_asked).detach();
            find
        });
        find.update(cx, |find, cx| {
            find.bar.field.select_all();
            cx.notify();
        });
        window.focus(&find.focus_handle(cx), cx);
        cx.notify();
    }

    fn find_asked(
        &mut self,
        _: &Entity<FindView>,
        event: &FindEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FindEvent::Search(step) => self.search(*step, cx),
            FindEvent::Closed => {
                self.find = None;
                self.terminal.end_search();
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }

    fn search(&mut self, step: Step, cx: &mut Context<Self>) {
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| {
                find.bar.run(&mut self.terminal, step);
                cx.notify();
            });
            cx.notify();
        }
    }

    fn find_older(&mut self, _: &FindOlder, _: &mut Window, cx: &mut Context<Self>) {
        self.search(Step::Older, cx);
    }

    fn find_newer(&mut self, _: &FindNewer, _: &mut Window, cx: &mut Context<Self>) {
        self.search(Step::Newer, cx);
    }

    fn previous_command(&mut self, _: &PreviousCommand, _: &mut Window, cx: &mut Context<Self>) {
        if self.say_unfollowed(cx) {
            return;
        }
        if self.terminal.jump_to_command(true) {
            cx.notify();
        }
    }

    fn next_command(&mut self, _: &NextCommand, _: &mut Window, cx: &mut Context<Self>) {
        if self.say_unfollowed(cx) {
            return;
        }
        if self.terminal.jump_to_command(false) {
            cx.notify();
        }
    }

    fn copy_output(&mut self, _: &CopyOutput, _: &mut Window, cx: &mut Context<Self>) {
        if self.say_unfollowed(cx) {
            return;
        }
        if let Some(text) = self.terminal.last_output() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn copy_command(&mut self, _: &CopyCommand, _: &mut Window, cx: &mut Context<Self>) {
        if self.say_unfollowed(cx) {
            return;
        }
        if let Some(text) = self.terminal.command() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// Says why the commands cannot be gone through, when they cannot, and
    /// whether that was so.
    fn say_unfollowed(&mut self, cx: &mut Context<Self>) -> bool {
        // A full-screen program has no commands to go through.
        if self.terminal.mode().alternate_screen {
            return false;
        }
        let remote = matches!(self.origin, Origin::Remote { .. });
        let tmux = self
            .kept
            .as_ref()
            .is_some_and(|request| request.tmux_session.is_some());
        let settings = &cx.global::<Preferences>().settings;
        let why = unfollowed(&Followed {
            heard: self.terminal.hears_the_shell(),
            remote,
            tmux,
            sent: self.sent_signals,
            allowed: settings.shell_marks,
            wanted: settings.signals_server_commands(),
        });
        if why.is_some() {
            self.unfollowed = why;
            cx.notify();
        }
        why.is_some()
    }

    /// The line under the terminal saying why its commands cannot be gone
    /// through.
    fn unfollowed_line(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let why = self.unfollowed?;
        let language = cx.global::<Preferences>().language;
        let said = language.text(match why {
            Unfollowed::Off => Text::UnfollowedOff,
            Unfollowed::NotAsked => Text::UnfollowedNotAsked,
            Unfollowed::NextConnection => Text::UnfollowedNextConnection,
            Unfollowed::Tmux => Text::UnfollowedTmux,
            Unfollowed::Shell => Text::UnfollowedShell,
        });
        let theme = appearance::interface(window.appearance(), cx);
        let (background, text) = theme.banner();
        let button = matches!(why, Unfollowed::Off | Unfollowed::NotAsked).then(|| {
            div()
                .id("command-settings")
                .flex_none()
                .px_2()
                .rounded_sm()
                .border_1()
                .border_color(appearance::colour(text))
                .child(SharedString::from(language.text(Text::SettingsMenu)))
                .on_click(cx.listener(|view, _, _, cx| {
                    view.unfollowed = None;
                    cx.emit(TerminalViewEvent::CommandSettings);
                    cx.notify();
                }))
        });
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .mx(px(-4.0))
                .mt(px(4.0))
                .px_3()
                .py_1()
                .bg(appearance::colour(background))
                .text_color(appearance::colour(text))
                .text_size(px(13.0))
                .font_weight(gpui::FontWeight::BOLD)
                .on_any_mouse_down(|_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .child(div().flex_1().min_w_0().child(SharedString::from(said)))
                .children(button)
                .into_any_element(),
        )
    }

    /// Where the link under the pointer really leads.
    fn link_label(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let address = self.terminal.hovered_link()?;
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        let refusal = (!address.openable).then(|| {
            div()
                .text_color(appearance::colour(theme.ansi[1]))
                .child(language.text(Text::LinkNotOpened))
        });
        Some(
            div()
                .absolute()
                .bottom(px(4.0))
                .left(px(4.0))
                .right(px(4.0))
                .flex()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .max_w_full()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .border_1()
                        .border_color(appearance::colour(theme.border()))
                        .bg(appearance::colour(theme.background))
                        .text_color(appearance::colour(theme.foreground))
                        .text_size(px(12.0))
                        .child(SharedString::from(address.brief()))
                        .children(refusal),
                ),
        )
    }

    /// Says that the program changed what the next paste will hold.
    fn clipboard_mark(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if !self.clipboard_written {
            return None;
        }
        let theme = appearance::interface(window.appearance(), cx);
        let (background, text) = theme.banner();
        let language = cx.global::<Preferences>().language;
        Some(
            div()
                .id("clipboard-written")
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .px_2()
                .rounded_sm()
                .bg(appearance::colour(background))
                .text_color(appearance::colour(text))
                .text_size(px(11.0))
                .child(SharedString::from(format!(
                    "{} ×",
                    language.text(Text::ClipboardWritten)
                )))
                .occlude()
                .on_click(cx.listener(|view, _, _, cx| {
                    view.clipboard_written = false;
                    cx.notify();
                })),
        )
    }

    /// What a pane of a synchronized tab says of its part in it.
    fn sync_mark(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        if !self.tab_synchronized {
            return None;
        }
        let theme = appearance::interface(window.appearance(), cx);
        let language = cx.global::<Preferences>().language;
        // Reversed for what receives, merely outlined for what is left out.
        let (label, (background, text)) = if self.synchronized {
            let label = format!("⇉ {}", language.text(Text::Participating));
            (label, theme.banner())
        } else {
            let label = language.text(Text::LeftOut).to_owned();
            (label, (theme.background, theme.foreground))
        };
        let cursor = self.terminal.cursor().map(|cursor| cursor.row);
        let mark = div()
            .absolute()
            .right(px(0.0))
            .px_2()
            .rounded_sm()
            .border_1()
            .border_color(appearance::colour(theme.foreground))
            .bg(appearance::colour(background))
            .text_color(appearance::colour(text))
            .text_size(px(11.0))
            .font_weight(gpui::FontWeight::BOLD)
            .child(SharedString::from(label));
        Some(if mark_on_top(cursor, self.find.is_some()) {
            mark.top(px(0.0))
        } else {
            mark.bottom(px(0.0))
        })
    }

    /// The menu of a right click, kept inside the window.
    fn menu_at(
        &self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = appearance::interface(window.appearance(), cx);
        let text = appearance::colour(theme.foreground);
        let hover = appearance::colour(theme.selection);
        let language = cx.global::<Preferences>().language;

        let entries = terminal_menu(language, self.holds())
            .into_iter()
            .enumerate()
            .map(|(rank, entry)| match entry {
                Entry::Separator => div()
                    .my_1()
                    .h(px(1.0))
                    .bg(appearance::colour(theme.chrome))
                    .into_any_element(),
                Entry::Item {
                    command,
                    label,
                    enabled,
                } => div()
                    .id(("menu", rank))
                    .px_3()
                    .py_1()
                    .child(label)
                    .when(!enabled, |item| item.opacity(0.4))
                    .when(enabled, |item| {
                        item.hover(|style| style.bg(hover)).on_click(cx.listener(
                            move |view, _, window, cx| {
                                view.menu = None;
                                window.dispatch_action(actions::of(command), cx);
                                cx.notify();
                            },
                        ))
                    })
                    .into_any_element(),
            });

        let list = div()
            .flex()
            .flex_col()
            .min_w(px(200.0))
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(appearance::colour(theme.chrome))
            .bg(appearance::colour(theme.background))
            .shadow_lg()
            .text_color(text)
            .text_size(px(13.0))
            // The terminal underneath must neither select nor lose its selection.
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            // A click elsewhere closes it, so that one menu at most is open.
            // One on this terminal is left to it, which keeps the click from
            // selecting.
            .on_mouse_down_out(cx.listener(|view, event: &MouseDownEvent, _, cx| {
                let own = view.placement.map(|placement| placement.bounds);
                if !own.is_some_and(|bounds| bounds.contains(&event.position)) {
                    view.menu = None;
                    cx.notify();
                }
            }))
            .children(entries)
            .children(agents::offered().then(|| {
                let label = if agents::is_shared(&cx.entity(), cx) {
                    "Stop sharing with the agent"
                } else {
                    "Share with an agent (prototype)"
                };
                div()
                    .id("menu-agent")
                    .px_3()
                    .py_1()
                    .child(label)
                    .hover(|style| style.bg(hover))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.menu = None;
                        agents::toggle(&cx.entity(), cx);
                        cx.notify();
                    }))
            }));

        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.0))
                .child(list),
        )
    }
}

fn button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        MouseButton::Right => Some(Button::Right),
        MouseButton::Navigate(_) => None,
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Only where the keyboard is: nothing takes it from elsewhere.
        if self.propose.is_some() && self.focus_handle(cx).contains_focused(window, cx) {
            cx.defer_in(window, Self::propose_vault);
        }
        // The theme follows the system and the choice of the user.
        let theme = appearance::theme(window.appearance(), cx);
        self.terminal.set_theme(theme);
        // Less than opaque lets what is behind the window be seen.
        let background = appearance::translucent(self.terminal.background(), theme.opacity);
        div()
            .id("terminal-view")
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .p(px(4.0))
            .bg(background)
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste_clipboard))
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(Self::find_older))
            .on_action(cx.listener(Self::find_newer))
            .on_action(cx.listener(Self::previous_command))
            .on_action(cx.listener(Self::next_command))
            .on_action(cx.listener(Self::copy_output))
            .on_action(cx.listener(Self::copy_command))
            .on_key_down(cx.listener(Self::key_down))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_hover(cx.listener(Self::pointer_over))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::mouse_up))
            // A selection is often released beyond the terminal.
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .children(self.summary_line(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(TerminalElement::new(cx.entity()))
                    // Under the summary, so that it covers neither it nor, the
                    // time of a line, what is being typed.
                    .children(self.sync_mark(window, cx))
                    .children(self.clipboard_mark(window, cx)),
            )
            // Near the prompt, which is at the bottom.
            .children(self.fill_line(window, cx))
            .children(agents::is_shared(&cx.entity(), cx).then(|| {
                let theme = appearance::interface(window.appearance(), cx);
                let (background, text) = theme.banner();
                div()
                    .id("agent-mark")
                    .px_2()
                    .bg(appearance::colour(background))
                    .text_color(appearance::colour(text))
                    .text_size(px(11.0))
                    .child("Shared with an agent: it can read this pane. Click to stop.")
                    .occlude()
                    .on_click(cx.listener(|_, _, _, cx| {
                        agents::toggle(&cx.entity(), cx);
                        cx.notify();
                    }))
            }))
            .children(self.unfollowed_line(window, cx))
            .children(self.link_label(window, cx))
            .children(self.find.clone())
            // The gate takes the place of the question it serves.
            .children(self.question.clone().filter(|_| self.gate.is_none()))
            .children(self.gate.clone())
            .children(self.chooser.clone())
            .children(self.menu.map(|position| self.menu_at(position, window, cx)))
    }
}

/// Text composed by the input method goes to the program once committed.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.composing.encode_utf16().count();
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing.clear();
        if !text.is_empty() {
            self.input(Typed::Text(text.to_owned()), cx);
        }
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        new_text.clone_into(&mut self.composing);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.cursor_bounds(cx)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::middle_paste;

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn the_selection_in_sight_is_pasted() {
        assert_eq!(
            middle_paste(some("now"), some("before"), None, some("copied")),
            some("now")
        );
    }

    #[test]
    fn a_copy_made_after_the_last_selection_is_pasted_once_nothing_is_selected() {
        assert_eq!(
            middle_paste(None, some("sel"), some("old"), some("new")),
            some("new")
        );
        assert_eq!(
            middle_paste(None, some("sel"), None, some("new")),
            some("new")
        );
    }

    #[test]
    fn the_last_selection_is_pasted_when_the_clipboard_did_not_change() {
        assert_eq!(
            middle_paste(None, some("sel"), some("same"), some("same")),
            some("sel")
        );
        assert_eq!(middle_paste(None, some("sel"), None, None), some("sel"));
    }

    #[test]
    fn the_clipboard_is_pasted_when_nothing_was_ever_selected() {
        assert_eq!(
            middle_paste(None, None, None, some("copied")),
            some("copied")
        );
        assert_eq!(middle_paste(None, None, None, None), None);
    }
}
