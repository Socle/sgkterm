# Tools

## Side panels

Snippets, tunnels and files open in a panel at the right of the terminals, one at
a time. Terminals narrow beside it; if they would fall under 20 columns, the panel
goes over them.

- Its button in the bar opens and closes it.
- Its shortcut or menu entry opens it with the keyboard, takes the keyboard back
  from a terminal, and closes it if it already has the keyboard.
- Escape returns to the terminal. The cross, ⌘W in the panel and the home page
  close it.

## Snippets

⇧⌘S (Ctrl+Shift+S). Sorted by folder; search by words, `tag:name` and
`folder:a/b`. Each snippet shows its command, with buttons to execute, insert,
copy, edit and (pressed twice) remove.

| In the panel | Effect |
|---|---|
| Return | Insert in the focused terminal (or synchronized panes), without a final Return |
| ⌘Return | Execute |
| ⌘N, ⌘E, ⌘⌫ twice | New, edit, remove |
| ⌘Return in the text editor | Save |

*Import/Export…* on the home page writes snippets to a file and reads them back
([import and export](servers.md#import-and-export)).

Colours only help reading: the text is sent as written. Copy gives what would be
sent, or the text as written if it has variables.

**Variables**

| Written | Meaning |
|---|---|
| `{{name}}` | Ask for a value |
| `{{name:value}}` | Propose a value |
| `{{name\|secret}}` | Hidden while typed, never kept |
| `\{{` | Literal braces |

Other braces stay as written.

> Values are inserted **as typed**, with no protection for the shell. A secret
> sent to a terminal may show there and stay in the server history.

Inserting several lines in a program that does not ask to be told of pastes would
run them: SGKterm asks first. In synchronized panes, any line break, and the Return
of an execution, is confirmed. Snippets are kept in clear in `snippets.toml`.

## Tunnels

⇧⌘T (Ctrl+Shift+Alt+T). A tunnel goes through a server of the inventory or a
destination. None starts by itself. The forwardings of `~/.ssh/config` are listed
too.

| Kind | What it does |
|---|---|
| Local | A port of this computer to a destination seen by the server |
| Remote | A port of the server to a destination seen from here; depends on the server's `GatewayPorts` |
| Dynamic | A SOCKS 5 proxy on this computer |

- Each line has its state and buttons to start, stop, edit and remove. The bar
  button counts open tunnels, and shows `?` when one asks something.
- A question appears on the panel if it has the keyboard; otherwise a button of
  the line answers it, so nothing covers a terminal you are typing in.
- Each tunnel has its own connection, with the same route, host keys, sign-in
  methods and vault as a session. It never delegates the ticket.
- It listens on the loopback. Another address must be typed and is confirmed at
  each start: anyone reaching it can use it without authentication. Any program of
  this computer can use a local port or the proxy.
- Tunnels stay open while the vault is locked, and stop when SGKterm quits.
- Connections of one tunnel share its SSH connection: a slow one slows the others.
  One that takes nothing for 15 seconds is closed; with several, the wait adds up
  (about 35 seconds measured with five).
- They are kept in `tunnels.toml`.

## Files

⇧⌘F (Ctrl+Alt+Shift+F), the folder button, the *Tools* menu, the palette or right
click on a terminal, in a tab with a single pane: with several, they are greyed,
and an open panel waits out of sight. The files of the server of the pane are read over
SFTP, on one more channel of its session. Nothing is asked of a server before you
ask.

**Browsing.** Double click or Return enters a folder or a link. ⌫ or the arrow
goes up, the house goes to the account folder, the circular arrow reloads.
Pointing at a line shows permissions and age.

**Actions**

- Fetch and send files and folders by button or right click; files dropped from
  the desktop are sent.
- Delete (after a question; **there is no way back**), copy and paste on the same
  server, rename, make a folder.
- *Edit* opens a private copy in the system program and sends back each save,
  unless the server file changed meanwhile.
- A button goes to the folder the shell announces.

**Limits**

- One transfer at a time per session. Nothing is replaced, resumed or started
  without your answer; a folder is counted before being copied.
- Files cannot be dragged from the panel to the desktop.
- A server is not trusted: a list stops at 20,000 names, 2 MiB of names or 30
  seconds and says it is partial. A name no file may bear is left out, and text
  that would reorder or colour the display is not shown.

## Running a command on several servers

Right click on a folder or a tag runs one line on each of its servers (50 at
most), without a terminal, and gathers the answers. Sensitive servers are named in
a confirmation. No question of a server is answered for you.
