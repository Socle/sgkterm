# Servers

## Home page

It opens at start, from the logo and with ⌘O (Ctrl+Shift+O), in the place of the
tabs. It comes back when the last tab closes.

| Area | Content |
|---|---|
| Top | Search, local terminal, quick connection, new server |
| Left | All servers, *Unsorted*, your folders, your saved views, and what manages them |
| Middle | Cards (while no search narrows them), then the servers, in their warning colour |
| Right (wide window) | The chosen server: its tags, its actions, and what applies to it, saying where a setting comes from |

- From *All servers*, the cards are the top folders, the six destinations
  connected to last and the [workspaces](terminals.md#workspaces). From a folder,
  they are its folders and the way back.
- In a narrow window, the actions of the chosen server go below the cards.
- An account and address typed in the search, such as `alice@server`, are
  connected to with Return when no server matches.

### Keyboard and mouse

- Tab moves through search, cards, servers, actions, folders. Arrows move within
  a part. Return opens.
- Right click on a server shows its actions.
- Right click on a folder chooses it and shows *New folder* (inside it), *Edit folder* and
  *Delete folder*, after opening or running on all it holds. *Unsorted* offers
  only *Edit folder*.
- Escape goes back to the tab; ⌘W too, and closes the window when no tab is left.

### Selecting several

| Action | How |
|---|---|
| Add or remove one | ⌘-click, or Space |
| A range | Shift-click |
| Everything listed | ⌘A, or *Select all* (which then reads *Deselect all*) |

The selection is moved, tagged or deleted together, then let go. Connecting to it
asks whether to [group them as panes or open one tab each](#opening-several-servers).
*Open beside* adds them to the tab shown.

## Folders and tags

- A server is in one folder, or at the top.
- Servers you add are **manual**.
- Servers of the directory arrive in **Unsorted**. They can be filed, tagged and
  set, but not renamed or removed. The directory groups are tags you cannot change.
- Tags are typed one at a time: Return or a comma makes a chip, removed by its
  cross. Existing tags are suggested.
- For several servers, a chip says how many carry it; typed again, it goes to all.
- A tag on a folder applies to everything in it, subfolders included. Forms show
  such tags apart; they are removed on that folder only.
- The colour of a tag says where it comes from: blue, written on the server;
  violet, given by a folder; green, given by a [tag rule](#tag-rules); grey, a
  directory group. Hovering it says so too. A tag given several times is shown
  once, in that order. The list of servers shows tags as plain text.
- In forms, lists of options open with a click, Space or an arrow, and typing
  reaches an option.
- Deleting a folder moves the folders in it up, with what they hold. Its own
  servers return to **Unsorted**; those you added can be removed instead, and
  cannot be moved to **Unsorted** by hand. The [filing rules](#filing-rules) into
  it can be moved up or removed.

## Settings of a folder or a server

The window that edits them has four tabs: *General*, *Connection*, *Access* and
*Session*. A name followed by a number says how many settings of that tab are set
there. Where nothing is set, the inherited value shows greyed, with where it
comes from beside it; *Inherit* gives up a value set there. Return saves from any
tab, and a refused value opens its tab. Left and Right change tab when the tab
names have the keyboard.

Each is inherited on its own:

- account, port, jump hosts (*Go through*: the servers the connection passes
  by to reach this one), key file, typed or picked with *Choose…*;
- order of the sign-in methods, ticket delegation,
  [agent forwarding](connecting.md#agent-forwarding);
- warning colour, [sensitive](terminals.md#synchronized-input) mark.

**Priority:** what you type, then the server, its folder, the folders above,
`~/.ssh/config`, then the usual value.

- `none` as jump hosts goes directly; `none` as key file offers none.
- A method the SSH configuration disables stays disabled.
- Inherited delegation reaches the destination only.
- A jump host set on a folder does not apply to that jump host itself.

**Which server is meant.** A server is designated by its name; if several share
it, by its path, such as `Production/Web/front`, or `/front` at the top. The full
name of a discovered server always designates it. An address and port typed by
hand that match a single server of the inventory take its settings. The SSH
configuration is asked about the address of a manual server, and about the name of
a linked one.

**Warning colour.** It shows on the tab, in a band above the terminal and in the
list, with the folder name, however the server was opened. A tab with several
panes shows one chip per colour, and each coloured pane its own band.

### Optional behaviours

All are off unless set.

| Setting | Effect |
|---|---|
| Commands on opening | Typed in the shell when it opens, one command a line (*+ Add a command*, *✕* to take one off), from the top folder down to the server. *No commands, not even those from above* cuts them all |
| Offer the kept password to `sudo` and `su` | Offered in a banner under the terminal at their prompt and no other; sent only on ⌘↩ (Ctrl+↩) or a click. The vault panel can turn it on everywhere; a folder or server set to *No* stays off |
| Variables | A name and a value a line, asked of the server with SSH `env` requests. The server sets only those its `AcceptEnv` allows and says nothing of the others. Added from the top folder down, a nearer value replacing the same name; *No variables, not even those from above* takes none. A value cannot hold a semicolon. Not for secrets: they are stored as written |
| Resume in `tmux` | Reopening the server joins its `tmux` session again |
| Record the session | Output only, as text or as a replayable asciicast, in files only you can read. It may hold secrets |
| Proxy | `socks5://` or `http://`; its password is kept in the vault, never in the address |

## Search and views

All words must be found. Operators:

| Operator | Meaning |
|---|---|
| `tag:`, `folder:` | Tag or folder |
| `source:manual`, `source:discovered` | Origin |
| `access:unverified` | Access not verified |
| `-` | Excludes |
| `"…"` | Keeps spaces |

Example: `folder:"Web servers" -tag:old`. *Save the view* keeps what is listed.

## Filing rules

A rule places a discovered server in a folder when it arrives, by directory group
or by name pattern (`*`, `?`). A rule may tick several groups: being in any one of
them is enough. The list of groups stays open while you tick; *Done* beside it
closes it. The first rule that fits wins. *Add a rule* is greyed out while
there is no folder to file into. The form shows which
servers match; the list shows what each rule looks at, where it files and how many
servers it matches.

- Rules are selected like servers, to remove, raise or lower them together. Edit
  one with a double click or Return.
- Saving a rule files the matching *Unsorted* servers at once.
- If it also matches servers filed elsewhere, they are listed and moved only if
  you confirm.
- *File unsorted servers* appears when a rule fits a server still waiting: one you
  put back, or one left by a removed or reordered rule.

## Tag rules

*Tag rules* give tags to servers, by directory group or by name pattern, separately
from filing rules. A pattern also fits manual servers, by their name.

- Every rule that fits a server applies; there is no order.
- Its tags stay only while it fits: edit or delete the rule, or take the server
  out of the group, and they go. They cannot be removed on the server.
- They are searched and opened together like any other tag.
- Versions of SGKterm older than this feature cannot read an organisation that
  holds tag rules; they leave the file as it is.

**Duplicates.** A manual server naming a discovered one is listed under
*Duplicates*. Once merged, the discovered server takes its folder, tags and settings and answers to
its name; only the server keys of the directory are then trusted.

## Import and export

*Import/Export…* writes part of the inventory and of the snippets to a file, to
give it to someone or to keep it, and reads such a file, an SSH configuration or
a CSV file.

**Export.** Tick the folders, what goes with them (servers added by hand, what is
said of the servers of the directory, tags, settings, filing rules, tag rules,
saved views) and the folders of snippets.

- Passwords, keys and the vault are never written; nor are tunnels, workspaces
  and the settings of the application.
- Accounts and key files, commands and variables, and saved views are not ticked
  at first. For a backup, tick them. What is written is written as it is,
  readable by anyone given the file.
- The folders leading to a ticked folder go with it, with their tags and
  settings, without their servers. A filing rule goes only with its folder. A
  jump host left out is written as its address.

**Import of such a file.** Tick what to take, and the folder to put it under, the
top one unless chosen.

- Commands, variables, proxies, jump hosts, key files, agent forwarding, ticket
  delegation, `sudo` filling and recording are listed and **not taken** unless
  ticked. Tick them to restore your own backup.
- Servers of the directory: apply what the file says to those you have, add the
  missing ones by hand, or leave them aside.
- What bears a name already there is kept, or replaced if you choose so. Nothing
  is removed.
- Copies of the files changed are kept first, as `*.before-import`.

**Import of another file** goes into the folder shown. Before doing anything it
says what it will add, refuse and leave aside. Servers already there (same name,
same folder) are unchanged. No secret is read.

**SSH configuration**

- `~/.ssh/config`: servers stay **linked** and are read from it at each
  connection. The macOS file chooser shows hidden folders with ⇧⌘.
- Any other file: servers are **copied** (address, account, port, jump hosts,
  first key file, sign-in methods, refused delegation, agent forwarding).

**CSV file**: UTF-8, separated by `,` or `;`, first line naming the columns in any
order. Only `name` is required; it is the address if none is given. At most 4 MiB
and 20,000 servers.

```csv
name,address,port,account,folder,tags,jump_hosts,key_file
front,front.example.org,22,deploy,Production/Web,web|critical,gateway,
gateway,192.0.2.10,,,Production,,,~/.ssh/id_ed25519
```

`folder` is a path under the chosen folder; `tags` are separated by `|`,
`jump_hosts` by `,` (between quotes if the file is separated by `,`).

## Discovered servers

With a valid ticket, SGKterm reads the directory of its realm at start, with each
new ticket, every four hours and on demand.

- A discovered server is opened with the account of the realm, unless another is
  typed, set or configured.
- Its short name is enough if no other server bears it and the SSH configuration
  says nothing of it.
- Without a valid ticket, the list is that of the last reading; refreshing asks
  for a ticket.
- The realm is that of the ticket. Its directory is found in the DNS, then among
  the servers of the Kerberos configuration, and recognised by what it says of
  itself. Realm, directory and kind can be set under *Directory settings*.

| Directory | Servers listed | Access | Host keys | Groups, as tags |
|---|---|---|---|---|
| FreeIPA | Those the HBAC rules let you open over SSH; every host, *access not verified*, if the rules cannot be read | Verified by the rules | Only those the directory records, when it records any | Host groups |
| Active Directory, Samba included | Enabled computers; Windows ones only on request | *Not verified*: the domain publishes no rule | Checked by hand, as for any server | Direct groups of the computer |
| Any other | None; signing in with the ticket still works | | | |

Only a complete reading removes a server. Removing more than a fifth of them waits
for your confirmation, and a removed server is kept 30 days.

Active Directory has been tried against
[Samba](../../tests/containers/README.md#active-directory) only, never against a
Microsoft domain.

## Opening several servers

*Open all* opens every server of a folder (subfolders included), or every server
with a tag (folder tags and directory groups count). Find it in the
[palette](terminals.md#command-palette) (`all`, or the name), on the home page
when a folder is shown, and in the right click of a folder or a tag.

A question comes first:

- *Group in panes*: as many new tabs as needed, in [panes](terminals.md#tabs-and-panes);
- *One tab each*.

Above 8 servers a stray Return opens nothing. Above 64, nothing opens.

- Connections open four at a time, so that a jump host does not refuse them.
- A password from the vault is tried by one connection at a time per account name.
  Once refused, the others ask instead, so that an outdated password does not lock
  the account.
- A question waits in its pane, and the tab shows `?`.
