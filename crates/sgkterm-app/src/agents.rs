// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What agents may reach: the panes shared with them, their requests, and the
//! local socket they come by. Nothing listens until the user allows it.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use gpui::{App, Entity, Global, WeakEntity};
use sgkterm_core::terminal::Readiness;
use sgkterm_core::{
    agent::{
        Settings,
        connect::Server,
        mask::mask,
        next_number,
        proposals::{Proposal, Proposals, State, What},
        trust::Trust,
    },
    i18n::Text,
    inventory::FolderId,
    mcp::{Allowed, Host, MAX_BYTES, Outcome, PaneInfo, Session, Wait, answer, poll},
    origin::Origin,
    terminal::Terminal,
};

use crate::{preferences, servers, terminal_view::TerminalView};

/// Clients connected at once.
const CLIENTS: usize = 4;
/// Between two looks at what a call waits for.
const LOOK: Duration = Duration::from_millis(200);
/// How long a command just sent keeps the next one from being run.
const HOLD: Duration = Duration::from_millis(700);
/// Between two looks for what may run without a click.
const RUN_EVERY: Duration = Duration::from_millis(300);
/// Between two looks for the new prompt of a line being emptied, and how many.
const EMPTIED_EVERY: Duration = Duration::from_millis(50);
const EMPTIED_LOOKS: u32 = 40;
/// The tag of a notice about no pane; no pane has that number.
const NOTICE: u64 = u64::MAX - 2;

struct Shared {
    number: u32,
    tab: u64,
    view: WeakEntity<TerminalView>,
}

#[derive(Default)]
struct Agents {
    settings: Settings,
    panes: Vec<Shared>,
    /// Whether the socket is open, which the accepting thread reads too.
    open: Option<Arc<Mutex<bool>>>,
    proposals: Proposals,
    /// The clients the user answered about, by the name they give themselves.
    clients: HashMap<String, bool>,
    asking: Option<String>,
    selection: Option<String>,
    diagnosis: Option<String>,
    /// The files the user let be read, by request.
    reads: HashMap<u64, String>,
    /// The request whose execution a second click confirms.
    armed: Option<u64>,
    /// Where commands run without a click, as the user said.
    trust: Trust,
    /// The requests whose panes were sent Ctrl+C without a click, once each.
    stopped: HashSet<u64>,
    /// The requests waiting for a new prompt, what was typed having been left.
    emptying: HashSet<u64>,
    /// Whether the thread of those runs is going.
    running: bool,
    held: HashMap<u32, Instant>,
}

impl Global for Agents {}

/// Reads the settings and listens if agents are allowed.
pub fn start(cx: &mut App) {
    let settings = preferences::folder()
        .map(|folder| Settings::load(&folder))
        .unwrap_or_default();
    let enabled = settings.enabled;
    cx.set_global(Agents {
        settings,
        ..Agents::default()
    });
    if enabled {
        open(cx);
    }
}

pub fn settings(cx: &App) -> Settings {
    cx.global::<Agents>().settings.clone()
}

/// Keeps the settings, and opens or closes the access accordingly.
pub fn keep(settings: Settings, cx: &mut App) -> io::Result<()> {
    let folder = preferences::folder().ok_or(io::ErrorKind::NotFound)?;
    settings.save(&folder)?;
    let enabled = settings.enabled;
    cx.global_mut::<Agents>().settings = settings;
    if enabled {
        open(cx);
    } else {
        stop_all(cx);
        close(cx);
    }
    drop_forbidden(cx);
    cx.refresh_windows();
    Ok(())
}

/// The socket clients come by.
pub fn socket() -> Option<PathBuf> {
    Some(preferences::folder()?.join("mcp/sock"))
}

/// What an agent is configured to run: the relay beside the application.
pub fn server() -> Option<Server> {
    let relay = std::env::current_exe().ok()?.with_file_name("sgkterm-mcp");
    Some(Server {
        command: relay.to_str()?.to_owned(),
        args: vec![socket()?.to_str()?.to_owned()],
    })
}

/// Whether the server of a pane is one never shared.
pub fn forbidden(view: &TerminalView, cx: &App) -> bool {
    let Origin::Remote {
        server: Some(server),
        ..
    } = &view.origin
    else {
        return false;
    };
    let catalog = servers::catalog(cx);
    let Some(entry) = catalog.entry(server) else {
        return false;
    };
    let mut folders = Vec::new();
    let mut next = entry.folder;
    while next != FolderId::UNSORTED
        && let Some(folder) = catalog.folder(next)
    {
        folders.push(folder.name.clone());
        next = folder.parent;
    }
    let tags: Vec<String> = [&entry.tags, &entry.inherited, &entry.ruled, &entry.groups]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    cx.global::<Agents>().settings.forbids(&folders, &tags)
}

/// Shares a pane of the tab `tab`; false when its server is never shared.
pub fn share(view: &Entity<TerminalView>, tab: u64, cx: &mut App) -> bool {
    if view.read(cx).agent_number.is_some() {
        return true;
    }
    if view.read(cx).is_empty_pane() || forbidden(view.read(cx), cx) {
        return false;
    }
    let agents = cx.global_mut::<Agents>();
    agents
        .panes
        .retain(|shared| shared.view.upgrade().is_some());
    // From 1 again once nothing is shared.
    let number = next_number(agents.panes.iter().map(|shared| shared.number));
    agents.panes.push(Shared {
        number,
        tab,
        view: view.downgrade(),
    });
    // A pane closed, or its whole tab: what it was allowed goes with it.
    let closed = view.entity_id();
    cx.observe_release(view, move |_, cx| {
        let found = cx
            .global::<Agents>()
            .panes
            .iter()
            .find(|shared| shared.view.entity_id() == closed)
            .map(|shared| shared.number);
        if let Some(number) = found {
            forget(number, cx);
            cx.refresh_windows();
        }
    })
    .detach();
    view.update(cx, |view, cx| {
        view.agent_number = Some(number);
        cx.notify();
    });
    true
}

/// Ends the share of a pane, and what waited on it.
pub fn unshare(view: &Entity<TerminalView>, cx: &mut App) {
    let Some(number) = view.read(cx).agent_number else {
        return;
    };
    forget(number, cx);
    view.update(cx, |view, cx| {
        view.agent_number = None;
        view.forget_agent_files();
        cx.notify();
    });
}

fn forget(number: u32, cx: &mut App) {
    let agents = cx.global_mut::<Agents>();
    agents.panes.retain(|shared| shared.number != number);
    agents.trust.revoke(number);
    agents.proposals.withdraw(number);
    if agents.panes.is_empty() {
        agents.selection = None;
        agents.diagnosis = None;
        agents.reads.clear();
    }
}

pub fn stop_all(cx: &mut App) {
    for (_, view) in shared(cx) {
        unshare(&view, cx);
    }
    let agents = cx.global_mut::<Agents>();
    agents.panes.clear();
    agents.asking = None;
}

fn drop_forbidden(cx: &mut App) {
    for (_, view) in shared(cx) {
        if forbidden(view.read(cx), cx) {
            unshare(&view, cx);
        }
    }
}

/// Whether other panes of its tab are shared too: one band then says it for all.
pub fn shares_tab(number: u32, cx: &App) -> bool {
    let panes = &cx.global::<Agents>().panes;
    panes
        .iter()
        .find(|shared| shared.number == number)
        .is_some_and(|found| {
            panes.iter().any(|other| {
                other.number != number && other.tab == found.tab && other.view.upgrade().is_some()
            })
        })
}

/// The shared panes still there, with their numbers.
pub fn shared(cx: &App) -> Vec<(u32, Entity<TerminalView>)> {
    cx.global::<Agents>()
        .panes
        .iter()
        .filter_map(|shared| Some((shared.number, shared.view.upgrade()?)))
        .collect()
}

pub fn view_of(number: u32, cx: &App) -> Option<Entity<TerminalView>> {
    shared(cx)
        .into_iter()
        .find(|(found, _)| *found == number)
        .map(|(_, view)| view)
}

/// The request waiting on a pane.
pub fn pending(number: u32, cx: &App) -> Option<Proposal> {
    cx.global::<Agents>().proposals.pending(number).cloned()
}

pub fn pending_open(cx: &App) -> Option<Proposal> {
    cx.global::<Agents>().proposals.pending_open().cloned()
}

pub fn request(id: u64, cx: &App) -> Option<Proposal> {
    cx.global::<Agents>().proposals.get(id).cloned()
}

/// Whether a click on a request can be taken: it still waits, and did not
/// just take the place of another.
pub fn answerable(id: u64, cx: &App) -> bool {
    request(id, cx)
        .is_some_and(|found| found.state == State::Pending && !found.settling(Instant::now()))
}

pub fn settle(id: u64, state: State, cx: &mut App) {
    let agents = cx.global_mut::<Agents>();
    agents.proposals.settle(id, state);
    if agents.armed == Some(id) {
        agents.armed = None;
    }
    cx.refresh_windows();
}

pub fn give_read(id: u64, content: String, cx: &mut App) {
    let agents = cx.global_mut::<Agents>();
    agents.reads.insert(id, content);
    agents.proposals.settle(id, State::Accepted);
    cx.refresh_windows();
}

/// A command of SGKterm itself asking to be run, as when a file needs rights.
pub fn propose(what: What, reason: String, cx: &mut App) {
    cx.global_mut::<Agents>()
        .proposals
        .add(what, reason, Instant::now());
    cx.refresh_windows();
}

/// Puts the command of a request at the prompts it is for, and runs it when
/// `run`. Only a click of the user comes here.
pub fn answer_commands(id: u64, run: bool, cx: &mut App) {
    let Some(proposal) = request(id, cx) else {
        return;
    };
    let Some(command) = proposal.next_command().map(str::to_owned) else {
        return;
    };
    if proposal.state != State::Pending || proposal.settling(Instant::now()) {
        return;
    }
    let views: Vec<_> = proposal
        .what
        .panes()
        .iter()
        .filter_map(|&number| Some((number, view_of(number, cx)?)))
        .collect();
    if views.len() != proposal.what.panes().len()
        || !views
            .iter()
            .all(|(number, view)| can_type(*number, view.read(cx), run, cx))
    {
        return;
    }
    // Never after something typed there: the command takes a line of its own.
    let typed: Vec<_> = views
        .iter()
        .filter(|(_, view)| view.read(cx).terminal.readiness() == Readiness::Typed)
        .map(|(_, view)| view.clone())
        .collect();
    if !typed.is_empty() {
        empty_lines(id, run, typed, cx);
        return;
    }
    for (number, view) in &views {
        view.update(cx, |view, cx| view.agent_type(&command, run, cx));
        if run {
            cx.global_mut::<Agents>()
                .held
                .insert(*number, Instant::now());
        }
    }
    let agents = cx.global_mut::<Agents>();
    agents.armed = None;
    agents.proposals.step(
        id,
        if run {
            State::Executed
        } else {
            State::Inserted
        },
    );
    cx.refresh_windows();
}

/// Leaves what was typed at these prompts with Ctrl+C, which keeps it on the
/// screen, then answers the request once the new prompts are there.
fn empty_lines(id: u64, run: bool, views: Vec<Entity<TerminalView>>, cx: &mut App) {
    if !cx.global_mut::<Agents>().emptying.insert(id) {
        return;
    }
    for view in &views {
        view.update(cx, |view, cx| view.agent_interrupt(cx));
    }
    cx.spawn(async move |cx| {
        for _ in 0..EMPTIED_LOOKS {
            cx.background_executor().timer(EMPTIED_EVERY).await;
            let emptied = cx.update(|cx| {
                views
                    .iter()
                    .all(|view| view.read(cx).terminal.readiness() == Readiness::Empty)
            });
            if emptied {
                cx.update(|cx| {
                    cx.global_mut::<Agents>().emptying.remove(&id);
                    answer_commands(id, run, cx);
                });
                break;
            }
        }
        // No new prompt came: the request stays marked, one Ctrl+C is enough.
    })
    .detach();
}

/// Sends Ctrl+C to the panes of a request where something may run. Only a
/// click of the user comes here. A request to stop is then answered; one with a
/// command goes on waiting for the prompt.
pub fn interrupt(id: u64, cx: &mut App) {
    if !answerable(id, cx) {
        return;
    }
    let Some(proposal) = request(id, cx) else {
        return;
    };
    let alone = matches!(proposal.what, What::Interrupt { .. });
    for &number in proposal.what.panes() {
        if let Some(view) = view_of(number, cx)
            && (alone || view.read(cx).agent_runs())
        {
            view.update(cx, |view, cx| view.agent_interrupt(cx));
        }
    }
    if alone {
        settle(id, State::Accepted, cx);
    }
    cx.refresh_windows();
}

/// The user lets the commands of agents run without a click, for a while, on
/// the panes of a request. Only their answer to the question comes here.
pub fn trust(panes: &[u32], cx: &mut App) {
    cx.global_mut::<Agents>().trust.give(panes, Instant::now());
    cx.refresh_windows();
    keep_running(cx);
}

/// Looks, while something may run without a click, for what can run now.
fn keep_running(cx: &mut App) {
    if std::mem::replace(&mut cx.global_mut::<Agents>().running, true) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(RUN_EVERY).await;
            if !cx.update(run_unasked) {
                break;
            }
        }
    })
    .detach();
}

/// Takes back the trust of panes, those of the tab whose band was clicked.
pub fn untrust(panes: &[u32], cx: &mut App) {
    for &pane in panes {
        cx.global_mut::<Agents>().trust.revoke(pane);
    }
    cx.refresh_windows();
}

pub fn trusts(pane: u32, cx: &App) -> bool {
    cx.global::<Agents>().trust.holds(pane, Instant::now())
}

/// How many of these panes are trusted and the minutes left, none when none is.
pub fn trusted(panes: &[u32], cx: &App) -> Option<(usize, u64)> {
    let (count, left) = cx.global::<Agents>().trust.held(panes, Instant::now())?;
    Some((count, left.as_secs().div_ceil(60)))
}

/// Runs what needs no click and whose prompt is ready; false once nothing is
/// trusted and no shell is left to leave.
fn run_unasked(cx: &mut App) -> bool {
    let now = Instant::now();
    cx.global_mut::<Agents>().proposals.expire(now);
    let waiting: Vec<u64> = {
        let agents = cx.global::<Agents>();
        agents
            .proposals
            .all()
            .filter(|proposal| agents.trust.allows(proposal, now))
            .map(|proposal| proposal.id)
            .collect()
    };
    for id in waiting {
        let Some(proposal) = request(id, cx) else {
            continue;
        };
        if proposal.settling(now) {
            continue;
        }
        if matches!(proposal.what, What::Interrupt { .. }) {
            cx.global_mut::<Agents>().proposals.mark_unattended(id);
            interrupt(id, cx);
            continue;
        }
        // What runs is in the way of a new command: it is stopped, as the user
        // would. Never for a later step of a plan, which waits for the former.
        let running = proposal
            .what
            .panes()
            .iter()
            .any(|&number| view_of(number, cx).is_some_and(|view| view.read(cx).agent_runs()));
        // Only where the user allowed it: leaving a shell waits its turn.
        let may_stop = cx
            .global::<Agents>()
            .trust
            .covers(proposal.what.panes(), now);
        if running && may_stop && proposal.done == 0 && cx.global_mut::<Agents>().stopped.insert(id)
        {
            interrupt(id, cx);
            continue;
        }
        let ready = request(id, cx).is_some_and(|proposal| {
            !proposal.settling(now)
                && proposal.what.panes().iter().all(|&number| {
                    view_of(number, cx).is_some_and(|v| can_type(number, v.read(cx), true, cx))
                })
        });
        if ready {
            cx.global_mut::<Agents>().proposals.mark_unattended(id);
            answer_commands(id, true, cx);
        }
    }
    let agents = cx.global::<Agents>();
    let leaving = agents
        .proposals
        .all()
        .any(|proposal| proposal.state == State::Pending && proposal.what.leaves());
    if leaving || agents.trust.left(Instant::now()).is_some() {
        return true;
    }
    cx.global_mut::<Agents>().running = false;
    // The band goes.
    cx.refresh_windows();
    false
}

/// Whether a command can be put at the prompt of a pane now, or run there.
pub fn can_type(number: u32, view: &TerminalView, run: bool, cx: &App) -> bool {
    let held = run
        && cx
            .global::<Agents>()
            .held
            .get(&number)
            .is_some_and(|since| since.elapsed() < HOLD);
    !held
        && view.is_ready()
        && match view.terminal.readiness() {
            // What was typed is left first: see `answer_commands`.
            Readiness::Empty | Readiness::Typed => true,
            Readiness::Busy | Readiness::Unfollowed => false,
        }
}

pub fn is_armed(id: u64, cx: &App) -> bool {
    cx.global::<Agents>().armed == Some(id)
}

/// The first of the two clicks a command that destroys takes on several panes.
pub fn arm(id: u64, cx: &mut App) {
    cx.global_mut::<Agents>().armed = Some(id);
    cx.refresh_windows();
}

/// The client waiting to be let in.
pub fn asking(cx: &App) -> Option<String> {
    cx.global::<Agents>().asking.clone()
}

pub fn let_in(allowed: bool, cx: &mut App) {
    let agents = cx.global_mut::<Agents>();
    if let Some(client) = agents.asking.take() {
        agents.clients.insert(client, allowed);
    }
    cx.refresh_windows();
}

pub fn give_selection(text: String, cx: &mut App) {
    cx.global_mut::<Agents>().selection = Some(cut(text));
}

pub fn give_diagnosis(text: String, cx: &mut App) {
    cx.global_mut::<Agents>().diagnosis = Some(cut(text));
}

fn cut(mut text: String) -> String {
    let mut end = text.len().min(MAX_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// What agents asked and the commands of the shared panes, secrets masked.
pub fn report(cx: &App) -> String {
    let agents = cx.global::<Agents>();
    let mut text = String::from("# Agent report\n\n## Requests\n");
    for proposal in agents.proposals.all() {
        let asked = match &proposal.what {
            What::Commands { pane, commands } => format!("pane {pane}: {}", commands.join(" ; ")),
            What::Group { panes, command } => format!("panes {panes:?}: {command}"),
            What::Interrupt { panes } => format!("panes {panes:?}: Ctrl+C"),
            What::Read { pane, path } => format!("pane {pane}: read {path}"),
            What::File { pane, path, .. } => format!("pane {pane}: change {path}"),
            What::Open { servers } => format!("open {}", servers.join(", ")),
        };
        text.push_str(&format!(
            "- {} — {:?}{}: {asked} ({})\n",
            proposal.id,
            proposal.state,
            if proposal.unattended {
                ", without a click"
            } else {
                ""
            },
            proposal.reason
        ));
    }
    for (number, view) in shared(cx) {
        let view = view.read(cx);
        text.push_str(&format!("\n## Pane {number} — {}\n", view.title()));
        for record in view.terminal.command_records(100) {
            let status = record
                .status
                .map_or_else(String::new, |status| format!("  [exit {status}]"));
            text.push_str(&format!(
                "\n```\n$ {}{status}\n{}\n```\n",
                record.command, record.output
            ));
        }
    }
    mask(&text)
}

struct Bridge<'a>(&'a mut App);

impl Host for Bridge<'_> {
    fn allowed(&mut self, client: &str) -> Allowed {
        let agents = self.0.global_mut::<Agents>();
        if !agents.settings.enabled {
            return Allowed::Closed;
        }
        match agents.clients.get(client) {
            Some(true) => Allowed::Yes,
            Some(false) => Allowed::No,
            None => {
                if agents.asking.is_none() {
                    agents.asking = Some(client.to_owned());
                }
                Allowed::Asking
            }
        }
    }

    fn panes(&self) -> Vec<PaneInfo> {
        let cx: &App = self.0;
        cx.global::<Agents>()
            .panes
            .iter()
            .filter_map(|shared| {
                let view = shared.view.upgrade()?;
                let view = view.read(cx);
                let server = match &view.origin {
                    Origin::Local => None,
                    Origin::Remote { typed, .. } => Some(typed.server.clone()),
                };
                Some(PaneInfo {
                    number: shared.number,
                    title: view.title().to_owned(),
                    server,
                    tab: u32::try_from(shared.tab).unwrap_or_default() + 1,
                })
            })
            .collect()
    }

    fn with_terminal(&mut self, pane: u32, act: &mut dyn FnMut(&mut Terminal)) -> bool {
        let Some(view) = view_of(pane, self.0) else {
            return false;
        };
        view.update(self.0, |view, _| act(&mut view.terminal));
        true
    }

    fn selection(&self) -> Option<String> {
        self.0.global::<Agents>().selection.clone()
    }

    fn diagnosis(&self) -> Option<String> {
        self.0.global::<Agents>().diagnosis.clone()
    }

    fn unattended(&mut self, id: u64) -> bool {
        let agents = self.0.global::<Agents>();
        agents
            .proposals
            .get(id)
            .is_some_and(|proposal| agents.trust.allows(proposal, Instant::now()))
    }

    fn covers(&self, panes: &[u32]) -> bool {
        let cx: &App = self.0;
        cx.global::<Agents>().trust.covers(panes, Instant::now())
    }

    fn proposals(&mut self) -> &mut Proposals {
        &mut self.0.global_mut::<Agents>().proposals
    }

    fn file_read(&self, id: u64) -> Option<String> {
        self.0.global::<Agents>().reads.get(&id).cloned()
    }
}

/// What a client thread asks of the interface, which owns the panes.
enum Ask {
    Line(String),
    Again(Wait),
}

type Request = (Ask, Arc<Mutex<Session>>, mpsc::Sender<Outcome>);

/// The newest request and the client waiting: what the windows show of agents.
fn shown(cx: &App) -> (Option<u64>, Option<String>) {
    let agents = cx.global::<Agents>();
    let newest = agents.proposals.all().last().map(|proposal| proposal.id);
    (newest, agents.asking.clone())
}

/// Marks the tabs of the panes a new request is for, draws it, and calls the
/// user back when they are elsewhere.
fn show_new(before: (Option<u64>, Option<String>), cx: &mut App) {
    let after = shown(cx);
    if before == after {
        return;
    }
    // What is to be answered, and the pane a click on the notice leads to; what
    // is asked above the tabs has none, and only brings the window forward.
    let mut waiting = after
        .1
        .is_some()
        .then(|| (NOTICE, "SGKterm".to_owned()))
        .filter(|_| before.1 != after.1);
    if before.0 != after.0
        && let Some(proposal) = after.0.and_then(|id| request(id, cx))
    {
        for &number in proposal.what.panes() {
            if let Some(view) = view_of(number, cx) {
                view.update(cx, |view, cx| view.signal_request(cx));
            }
        }
        let alone = cx
            .global::<Agents>()
            .trust
            .allows(&proposal, Instant::now());
        if proposal.state == State::Pending && !proposal.replaces && !alone {
            let pane = proposal.what.panes().first();
            waiting = Some(pane.and_then(|&number| view_of(number, cx)).map_or_else(
                || (NOTICE, "SGKterm".to_owned()),
                |view| (view.entity_id().as_u64(), view.read(cx).title().to_owned()),
            ));
        }
    }
    if before.0 != after.0
        && let Some(proposal) = after.0.and_then(|id| request(id, cx))
        && proposal.what.leaves()
    {
        keep_running(cx);
    }
    // The command is not in the notice, which a locked screen may show.
    if let Some((tag, title)) = waiting
        && cx.active_window().is_none()
    {
        let language = cx.global::<preferences::Preferences>().language;
        sgkterm_macos::notice::attention(preferences::EDITION.identifier());
        sgkterm_macos::notice::show_about(tag, &title, language.text(Text::AgentWaits));
    }
    cx.refresh_windows();
}

/// Opens the socket, once.
fn open(cx: &mut App) {
    if cx.global::<Agents>().open.is_some() {
        return;
    }
    // Asked while the user looks: unseen, the question goes away unanswered.
    sgkterm_macos::notice::ask_permission();
    match listen(cx) {
        Ok(open) => cx.global_mut::<Agents>().open = Some(open),
        // Said on the page of the settings, where the agents then stay unreached.
        Err(error) => eprintln!("agents: {error}"),
    }
}

fn close(cx: &mut App) {
    let Some(open) = cx.global_mut::<Agents>().open.take() else {
        return;
    };
    *open.lock().unwrap_or_else(PoisonError::into_inner) = false;
    if let Some(socket) = socket() {
        // Wakes the accepting thread, which then ends.
        let _ = UnixStream::connect(&socket);
        let _ = fs::remove_file(socket);
    }
}

/// Opens the socket, in a folder only its user enters.
fn listen(cx: &mut App) -> io::Result<Arc<Mutex<bool>>> {
    let socket = socket().ok_or(io::ErrorKind::NotFound)?;
    let folder = socket.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(folder)?;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))?;
    let listener = bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;

    let open = Arc::new(Mutex::new(true));
    let still = open.clone();
    let (requests, received) = async_channel::bounded::<Request>(CLIENTS);
    thread::spawn(move || {
        let clients = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming().flatten() {
            if !*still.lock().unwrap_or_else(PoisonError::into_inner) {
                break;
            }
            if clients.fetch_add(1, Ordering::SeqCst) >= CLIENTS {
                clients.fetch_sub(1, Ordering::SeqCst);
                continue;
            }
            let (requests, clients) = (requests.clone(), clients.clone());
            thread::spawn(move || {
                let _ = serve(stream, &requests);
                clients.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    // The panes belong to the interface: they are read there.
    cx.spawn(async move |cx| {
        while let Ok((ask, session, reply)) = received.recv().await {
            let outcome = cx.update(|cx| {
                let before = shown(cx);
                let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
                let now = Instant::now();
                let outcome = match ask {
                    Ask::Line(line) => answer(&line, &mut session, &mut Bridge(cx), now),
                    Ask::Again(wait) => match poll(&wait, &mut session, &mut Bridge(cx), now) {
                        Some(reply) => Outcome::Reply(reply),
                        None => Outcome::Wait(wait),
                    },
                };
                show_new(before, cx);
                outcome
            });
            let _ = reply.send(outcome);
        }
    })
    .detach();
    Ok(open)
}

/// Takes the place of a socket left by a run that ended, never of one in use.
fn bind(socket: &Path) -> io::Result<UnixListener> {
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::from(io::ErrorKind::AddrInUse));
    }
    let _ = fs::remove_file(socket);
    UnixListener::bind(socket)
}

fn serve(stream: UnixStream, requests: &async_channel::Sender<Request>) -> io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let session = Arc::new(Mutex::new(Session::default()));
    let ask = |ask| {
        let (reply, answered) = mpsc::channel();
        requests
            .send_blocking((ask, session.clone(), reply))
            .ok()
            .and_then(|()| answered.recv().ok())
    };
    let mut line = Vec::new();
    loop {
        line.clear();
        // One byte past the bound tells that the line is too long.
        let limit = MAX_BYTES as u64 + 2;
        if (&mut reader).take(limit).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let whole = line.last() == Some(&b'\n');
        let text = String::from_utf8_lossy(&line).trim_end().to_owned();
        let Some(mut outcome) = ask(Ask::Line(text)) else {
            return Ok(());
        };
        loop {
            match outcome {
                Outcome::Silent => break,
                Outcome::Reply(reply) => {
                    writer.write_all(reply.as_bytes())?;
                    writer.write_all(b"\n")?;
                    break;
                }
                Outcome::Wait(wait) => {
                    thread::sleep(LOOK);
                    let Some(next) = ask(Ask::Again(wait)) else {
                        return Ok(());
                    };
                    outcome = next;
                }
            }
        }
        if !whole {
            return Ok(());
        }
    }
}
