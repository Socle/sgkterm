# AI agents

An agent such as Claude Code, Codex or Cursor can read the panes you share and
propose commands. Nothing it asks runs without your click, unless you choose
otherwise for some panes, for 30 minutes (see *Without asking*). SGKterm carries no
model and sends nothing by itself: the agent is yours, and so is what it sends to
the provider of its model.

## Set up

1. Right-click a terminal, **Share with an agent**. The first time, SGKterm says
   what that means and asks you to allow it.
2. **Settings → Agents** opens. Next to your agent, click **Connect**.
3. Restart the agent. Ask it, for example, "what do you see in SGKterm?".
4. SGKterm asks, above the tabs, whether this client may read your shared panes.
   Click **Allow**. It asks once each time SGKterm is started.

**Connect** adds one entry, `sgkterm`, to the configuration of the agent and
leaves the rest as it is. A copy of the former file is kept beside it, ending in
`.sgkterm-backup`. **Remove** takes the entry out.

| Agent | File |
|---|---|
| Claude Code | `~/.claude.json` |
| Codex | `~/.codex/config.toml` |
| Cursor | `~/.cursor/mcp.json` |

Another agent that speaks the Model Context Protocol (stdio): **Copy the block**
and paste it in its configuration. The program is `sgkterm-mcp`, beside
SGKterm; its only argument is the socket of SGKterm.

## Share

| Menu of a terminal | Effect |
|---|---|
| Share with an agent | This pane |
| Share the whole tab with an agent | Every pane of the tab |
| Give the selection to the agent | The selected text only, without sharing the pane |

A shared pane says so under it, with its **number**: that number is how the agent
names it, which tells apart two panes of the same title. **Stop** ends the share;
closing the pane or its tab does too. Numbers start again at 1 once nothing is
shared. **Settings → Agents** has **Stop all sharing**.

A diagnosis of a connection has a button **Give to the agent**.

### Never shareable

In **Settings → Agents**, click the folders and tags whose servers must never be
shared, such as production. A terminal of this computer can always be shared by
you.

The rules follow the server SGKterm connected to. A `ssh` or `sudo -i` typed
inside the pane is not known to them.

## What the agent reads

Only what a shared pane shows: not hidden text, not passwords typed without
echo. Commands are read one by one with their output and exit status, a log that
scrolls is followed by its new lines, and `top` or `htop` are read as the screen
they show.

Command by command needs the shell to signal its commands: see
[command tracking](terminals.md). Without it the mark says *without command
tracking*, the agent reads the last lines, and you can only copy what it
proposes.

Recognised secrets (passwords, tokens, private keys) are replaced by `***`. **This
is a help, not a guarantee**: do not share a pane showing what must not leave your
computer.

What servers write is data for the agent, but a model may still obey a sentence
it reads. This is why nothing runs without you: read the command before you click.

## Proposals

A proposal shows under the pane, with the whole command and the reason given.
One made for several panes shows once, below them all, naming them.

When SGKterm is not in front, a system notification says that an agent waits for
your answer; a click on it leads to the pane. The command is not written in it,
as a locked screen may show notifications.

| Button | Effect |
|---|---|
| Insert | Puts it at the prompt; you press Return |
| Execute | Puts it and sends Return |
| Stop it (Ctrl+C) | Shown while something runs there; the command then waits for the prompt |
| Copy | To the clipboard |
| Refuse | Tells the agent so |

- **Insert** and **Execute** need a prompt. The command takes a line of its own:
  what you had typed there is left with Ctrl+C first, and stays on the screen.
- Both need the commands of the pane to be followed. Else only **Copy** is
  offered, and the request says why. On a server, tick **Settings → Terminal →
  Follow the commands of servers**, then open the server again.
- A command is one line, without control or invisible characters.
- A command of more than 1,200 bytes is not executed at once: insert it and read
  it first.
- A command that removes, stops or overwrites is flagged. On several panes, it
  takes two clicks. The list of what is flagged is not complete.
- A plan is approved one command at a time.
- A command for several panes names them and runs on all of them.
- A proposal expires after five minutes. One waits at a time on a pane: a new
  one takes its place, and its buttons answer after a second only, so that a click
  aimed at the former one does nothing.

### sudo

`sudo` asks its password in the pane, as when you type the command. You type it,
or accept what SGKterm offers from the vault. The agent never sees it and cannot
confirm it. While `sudo` remembers it, a later command you execute as root is not
asked it again.

### Files

The agent can ask to read a file, then propose a new content. You see the
difference, and nothing is written before **Write the file**. The former content
is kept in the folder of SGKterm (`mcp/backups`). If your account may not write
the file, the new content is sent to your home folder and a `sudo cp` command is
proposed. Files of more than 64 KiB are not handled, nor files holding masked
values.

### Opening a server

The agent can ask for a server by name; it never sees your inventory. SGKterm
asks you above the tabs.

One request may name several servers, tags or folders. The names do not need to
be exact: spaces, dashes and case do not count. Else the servers whose name holds
every word are meant, and when none does, the words are searched as in the
inventory, groups and tags included. The banner lists what answers; **Open all and share** opens
them in the panes of one new tab (16 at most) and shares those panes only. When
there are six at most, one of them can be opened instead. A server that cannot
be opened says why in its pane.

### Stopping what runs

The agent can ask to stop a `tail`, a `watch` or a command that hangs: a click on
**Stop it (Ctrl+C)** sends Ctrl+C to the panes it names, and nothing else.

When several panes of a tab are shared, each shows only its number in a corner. To
stop sharing one of them, or the whole tab, right-click a pane.

## Without asking

`exit`, alone, needs no click on any shared pane: the agent leaves the shell, and
the tab or pane closes as when you type it. It waits for a prompt and
stops nothing that runs: where a command runs and the panes were not allowed, the
agent is told at once that the shell was not left. Anything chained to `exit`
takes the usual click.

Clicking each command gets long. Beside the answers to a request, **Ask only for
risky commands…** lets the others run by themselves, and Ctrl+C with them, on the
panes that request names and no other, for 30 minutes, after you confirmed. The
question gives their numbers. A red band with **Ask each time again** shows above
the tab of those panes, and that tab is marked **auto**: commands keep running
in it while you look at another. Closing a pane or its tab ends what it was allowed.

A new command stops what runs in its pane first, **also what you started
yourself**. A later step of a plan waits for the former one instead.

**What you accept:** the agent can then change or break those machines without you
seeing it coming, also when a text it read, a line of a log for instance, misled
it.

These still take a click: `sudo`, `su` and the like; commands recognised as
destroying, stopping or writing a file (`rm`, `systemctl restart`, `mv`, `>`,
`sh -c`…) or ordinarily changing the machine (removing a package, `kubectl
delete`, `git reset --hard`, `rsync --delete`, `umount`…); files; servers to
open. The list is a safety net, **not a
guarantee**: a script, or a command written in an unusual way, gets through it.
A command also waits while its pane is not followed or not at a prompt.
SGKterm never types a password for the agent, and the report says which commands
ran without a click.

Folders and tags never shared stay so: put production there.

## What is kept

The requests are kept in memory, at most 200, and forgotten when SGKterm quits.
The log of the application gets none of them. **Save a report** writes the
requests and the commands of the shared panes to a file you choose, secrets
masked as above.

## Limits

4 clients at once, 500 lines read at once (of the output of a command too), the
last 10,000 lines searched, 64 KiB an answer, 20 commands in a
plan, 20 panes in a group.

The access is a socket of your computer, in a folder only your account enters. No
network port is opened. Any program running under your account can use it, and is
asked about in the same way, by the name it gives itself.

## Troubleshooting

| The agent says | Do |
|---|---|
| SGKterm cannot be reached | Start SGKterm; check **Allow agent access** in Settings → Agents |
| The user did not let this client in | Restart SGKterm, then accept the question |
| No pane is shared | Right-click a terminal, **Share with an agent** |
| It does not know SGKterm | Restart the agent; in Settings → Agents, the state should be *connected* |

To turn everything off: untick **Allow agent access**. **Remove** takes SGKterm
out of the configuration of each agent.
