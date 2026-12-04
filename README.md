# SGKterm

Desktop SSH client, under the [Mozilla Public License 2.0](LICENSE). See
[CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).

SGKterm comes with no warranty and no guaranteed support. The name *SGKterm* and
its icon are not covered by the licence: a modified version distributed to others
must use its own.

Using SGKterm? Read the [user guide](docs/user-guide.md).

## Layout

| Path | Content |
|---|---|
| `crates/sgkterm-core` | Domain logic, independent from any user interface |
| `crates/sgkterm-app` | Desktop application, drawn with GPUI |
| `crates/sgkterm-macos` | What SGKterm asks the system: Touch ID (through a Swift bridge), sleep, secure input, file marks, notices and updates |
| `crates/sgkterm-krb5` | The calls to MIT Kerberos |
| `crates/sgkterm-dns` | The services a domain announces, asked to the resolver of the system; with `sgkterm-krb5` and `sgkterm-macos`, the only `unsafe` code |
| `vendor/ldap3` | The LDAP library, with a correction awaiting a release |
| `scripts` | Checks, run locally and in CI |
| `tools` | Linux toolchain image |
| `tests/gates` | Inputs that the home-made checks must reject |
| `tests/containers` | Disposable Kerberos realm and SSH servers |
| `.github/workflows` | CI and release preparation |

## Working on the code

Write the test first. The core must keep at least 80 % line coverage.

What costs time in the core is measured, without thresholds, by:

```bash
cargo run --release --package sgkterm-core --example measure
```

macOS needs `rustup` and Xcode with its Metal toolchain; the Rust version comes
from `rust-toolchain.toml`. Linux needs the packages of
[tools/linux-packages.txt](tools/linux-packages.txt).

On macOS, SGKterm embeds its own MIT Kerberos. Build it once, and again when the
script changes; it downloads the releases of MIT Kerberos and OpenSSL, checks
their fingerprints and installs them in `.kerberos/`. They look for their plugins
where an application would install them, so a build run outside one, as with
`cargo run`, signs in without one-time codes unless `KRB5_CONFIG` names a file
setting `plugin_base_dir` to `.kerberos/prefix/lib/krb5/plugins`:

```bash
scripts/build-kerberos.sh
```

Linux builds use the Kerberos of the system. To look at the interface on Linux
without a desktop, `scripts/linux-screen.sh` runs it in a container on a screen
that only exists in memory, and plays a script of keys, clicks and screenshots
over it; see its first lines. It judges neither a window manager, Wayland, a
graphics card nor input methods.

```bash
cargo run --package sgkterm-app
```

To try changes, assemble `target/release/SGKtermDev.app`:

```bash
scripts/package-macos.sh
```

That build, like `cargo run`, is *SGKterm Dev*: its identifier, name and files are
its own (see [Settings](#settings)), so it never touches those of the SGKterm in
use. At its first start it offers to copy the files of SGKterm, and its menu does
so later; what it held is then kept in a folder beside. To use SGKterm every day,
assemble the application its users get, then move `target/release/SGKterm.app` to
`/Applications`. A published application updates itself and must open on any Mac,
so it is assembled with the public key that verifies its updates (see
[Updates](#updates)) and a Developer ID certificate (see
[Releasing](#releasing)):

```bash
SGKTERM_SIGN_IDENTITY='Developer ID Application: <name> (<team>)' SGKTERM_UPDATE_KEY='<public key>' scripts/package-macos.sh --publish
```

One instance at a time uses a folder: a second one says so and leaves.

It carries Kerberos and OpenSSL, its update engine, the icon made by `scripts/make-icon.sh` from the
drawings in `crates/sgkterm-app/assets/icon/`, and the licences of everything it
is made of. A
release is checked before being given: no folder of the computer that built it,
no file asking for a newer macOS than 26, the oldest announced, and every
licence there (`scripts/check-bundle.sh`). A build for trying is signed ad hoc:
it opens on the Mac that built it. To keep one identity from a build to
the next, create a self-signed *Code Signing* certificate in Keychain Access
(Certificate Assistant, Create a Certificate) and name it in
`SGKTERM_SIGN_IDENTITY`.

```bash
cargo test --workspace
```

All other checks run in containers (Docker or OrbStack).

```bash
scripts/in-docker.sh scripts/check.sh
```

```bash
scripts/scan.sh
```

Tests that need servers use the disposable ones of
[tests/containers](tests/containers/README.md), never a real realm.

### Linux packages

Build the program in release mode in the toolchain container (it lands in the
volume `/target`; copy it to `target/linux-release/sgkterm`), then:

```bash
scripts/package-linux.sh build   # a .deb and an .rpm in target/dist-linux/<version>
scripts/package-linux.sh check   # installs, updates and removes them on Debian, Ubuntu and Fedora
```

`repo` signs apt and rpm repositories with the key named in `SGKTERM_REPO_KEY`,
read from the keyring folder `GNUPGHOME`.

## Updates

The published application looks for a new version at each start and once a day,
and when asked through *Check for Updates…* in the *SGKterm* menu; the item below
turns the search off. Only the feed is requested: nothing about the computer is
sent. A version is proposed, never installed on its own. If restarting would cut
short a session on a server, a tunnel or a local terminal you typed in, it waits
until you quit. Once you chose to install a version, quitting installs it.

The engine is [Sparkle](https://sparkle-project.org), fetched by
`scripts/fetch-sparkle.sh` and checked against its fingerprint. It accepts a version only from a
signed feed naming a signed archive. The maintainer creates the key pair once, on
their Mac; the private key stays in their keychain, with a copy kept offline, and
the command prints the public key:

```bash
scripts/fetch-sparkle.sh && .sparkle/release/bin/generate_keys --account sgkterm
```

Without that key and the signing certificate, installed applications accept no
further version.

To try updates, a build for trying is given the key and the address of a feed
served on the computer:

```bash
SGKTERM_UPDATE_KEY='<public key>' SGKTERM_UPDATE_FEED=http://127.0.0.1:8123/appcast.xml SGKTERM_VERSION=0.1.0 scripts/package-macos.sh
```

Without them, `cargo run` and a build for trying have no update engine and no
update menu.

## Releasing

Publishing takes, on the maintainer's Mac only and kept in their keychain:

- a *Developer ID Application* certificate of their Apple Developer account;
- the update key above;
- the credentials the notary service asks for, saved once under a name. The
  command asks for an app-specific password of the Apple account:

```bash
xcrun notarytool store-credentials ssh-app-notary --apple-id '<Apple account>' --team-id '<team>'
```

The certificate with its private key, and the update key (`generate_keys
--account sgkterm -x <file>`), are copied somewhere offline before the first
release.

From a checkout of the version's tag, with nothing uncommitted:

```bash
SGKTERM_SIGN_IDENTITY='Developer ID Application: <name> (<team>)' SGKTERM_UPDATE_KEY='<public key>' scripts/release.sh <version>
```

It assembles the application with the hardened runtime and no entitlement
(`scripts/check-signature.sh`), **sends it and its disk image to Apple** to be
notarised, staples both, has Gatekeeper judge them and writes the signed update
feed, all in `target/dist/<version>`. It publishes nothing.

## Connecting

Command-N (Control-Shift-N on Linux) asks for a server, written
`account@address:port`, and optionally for jump hosts, separated by commas, and a
private key file. SGKterm shows the Kerberos ticket first, then offers the key file
named, the keys of the SSH agent and the usual files of `~/.ssh`, before asking for
a password.

While the destination is typed, SGKterm offers (arrows, then Return) the last 20
destinations that reached a shell, the latest first, with their jump hosts and key
file, then the servers named in `~/.ssh/config` and those of the
[inventory](#inventory). Names made for Git, logging in as
`git` or leading to a forge such as `github.com`, are not offered; typed, they work
as any other. Neither are the names SGKterm cannot open, such as those reached
through a `ProxyCommand`. The recent destinations are kept in clear in
`recent.toml`, in the folder of SGKterm (see below): the cross beside one forgets
it, and deleting the file forgets them all.

SGKterm reads `~/.ssh/config`, never writes it, and applies:
`Host`, `Include`, `HostName`, `User`, `Port`, `IdentityFile`, `IdentitiesOnly`,
`IdentityAgent`, `ProxyJump`, `UserKnownHostsFile`, `GlobalKnownHostsFile`,
`HostKeyAlias`, `ConnectTimeout`, `ServerAliveInterval`, `ServerAliveCountMax`,
`PreferredAuthentications`, `PubkeyAuthentication`, `PasswordAuthentication`,
`GSSAPIAuthentication`, `GSSAPIDelegateCredentials` and `ForwardAgent` (`yes` or
`no`; a socket or a variable is ignored).
A server reached through a `ProxyCommand` is refused. The other options, and whole
`Match` blocks, are ignored and named in the terminal. A session opens no
forwarding; those the file writes are offered as [tunnels](#tunnels).

It reads the known hosts files of OpenSSH and records the keys you accept in the
`known_hosts` file of its own folder (see below); it never writes to `~/.ssh`. A
server whose key changed is refused.

## Diagnosing a connection

*Diagnose Connection…*, in the *Tools* menu or a right click in the terminal of
a server, which a failed connection recalls, *Diagnose* in the inventory, with
one server chosen, and in a quick connection, follow the opening of the
connection step by step: the ticket held, for a server of the inventory where
each of its settings comes from, the account and methods of each server of the
route, the addresses found, the time to reach it, its key and why it is trusted,
the methods it offers, the keys presented, what became of each method and why
Kerberos was not used, with how long each answer took. It stops once the account
is open: no shell, no forwarding. Questions are asked as for a session, and a
key you accept is recorded; nothing is taken from the vault.

*Copy report* hides the names of the servers and accounts, the realm, the
folders of the inventory, the addresses, the key fingerprints, the paths of key
files and your home folder, so that the report can be given to someone outside;
read it before you send it, as a message of a server can name things in ways
that are not recognised. *Copy complete report* hides nothing. Neither is sent
anywhere or written to disk.

## Machine summary

*Machine summary*, in the menu of a right click on a terminal, the *Tools* menu and
the palette, reads what the server of the session is: system and version, time up,
load, memory and the disk of `/`. A line above the terminal shows it until closed.
A server or a folder of the [inventory](#inventory) can also ask for it on
connecting; nothing asks unless set.

It is read once, by a fixed command that only reads, on a channel of its own:
nothing is typed in the terminal nor enters the history of the shell. **The server
may log that command**, and on an account with a forced command, asking runs that
command once more. Linux only; elsewhere, or when the server refuses the channel,
nothing shows unless you asked, and the session goes on.

## Agent forwarding

A server is lent your SSH agent only if the [inventory](#settings) or the SSH
configuration says so; nothing does by default. The programs of that server, its
administrators included, can then use the keys of the agent, though not read
them, for as long as the session lasts: the terminal says so as it opens. Only
the destination of a session is lent it, never a jump host nor a
[tunnel](#tunnels).

## Kerberos

SGKterm uses the ticket of the computer, however it was obtained, and asks the
server named `host/<name>`, the name being the one connected to. When Kerberos does
not open an account, the terminal says why and the other methods follow; holding no
ticket is said only if nothing else works. The ticket is delegated to a server only
if the SSH configuration or the [inventory](#inventory) asks for it, or, with
`ticket_delegation`, to the servers the realm marks as safe; a jump host never
receives it unasked.

The ticket button, or ⇧⌘K, shows where you stand and obtains a ticket with your
password and, for an account that needs one, a one-time code. A computer not
configured with the authority of the realm needs `kerberos_ca_file` for a code.
Ticked, *Renew this ticket* renews it before its end and tells you when it ends;
with the password kept in the vault, and no code, the next ticket is obtained on
its own once the vault is open. A refused sign-in is never retried on its own, so
that the account is not locked.

## Discovered servers

With a valid ticket, SGKterm reads the directory of its realm, at the start, with
each new ticket, every four hours and on demand, and adds its servers to the
[inventory](#inventory). A discovered server is opened with the account of the
realm, unless another is written, set or configured. Its short name will do when it
is the only one bearing it and the SSH configuration says nothing of it. Without a
valid ticket, the list is that of the last reading, and refreshing it asks for a
ticket.

The realm is that of the ticket; its directory is found in the DNS, then among the
servers the Kerberos configuration lists, and recognised by what it says of itself.
Realm, directory and its kind can be set under *Directory settings* in the
inventory.

| Directory | Servers listed | Access | Host keys | Groups, as tags |
|---|---|---|---|---|
| FreeIPA | Those the HBAC rules let you open over SSH; every host, *access not verified*, when the rules cannot be read | Verified by the rules | Only those the directory records, when it records any | Host groups |
| Active Directory, Samba included | Enabled computers, those running Windows only on request | *Not verified*: the domain publishes no rule | Checked by hand, as for any server | The groups the computer is a direct member of |
| Any other | None: signing in with the ticket still works | | | |

Only a reading that got everything removes a server; removing more than a fifth of
them waits for your confirmation, and a removed server is kept 30 days. Active Directory has been tried
against [Samba](tests/containers/README.md#active-directory), never against a
Microsoft domain.

## Inventory

The home page opens at start, from the logo and with ⌘O (Control-Shift-O on
Linux), in the place of the tabs; it comes back when the last tab closes. At its
top, the search, a local terminal, a quick connection and a new server. An account
and an address typed there, such as `alice@server`, are connected to with Return
when no server answers the search.

Down the left, every server, those waiting to be filed (*Unsorted*), your folders
and your saved views, with what manages them below. In the middle, cards, while no
search narrows them: from every server, the folders of the top, the six
destinations connected to last and the [workspaces](#workspaces); from a folder,
the folders it holds, and the way back above. The servers follow, in their warning
colour. In a wide window, the chosen one is described on the right: its tags, what
can be done to it, and what applies to it, saying where a setting comes from when
something set it. In a narrower one, those buttons go below the cards.

Tab moves through the search, the cards, the servers, what acts on them, then the
folders; the arrows move within a part; Return opens the chosen card or server. A
right click on a server offers what acts on it. Connecting to several selected
servers asks whether to group them as [panes](#panes) or to open
[one tab each](#opening-several-servers). *Open beside* adds them to the tab
shown. Escape goes back to that tab; ⌘W does too, and closes the window when no
tab is left.

A server is in one folder, or at the top. Servers you add are *manual*; those of
the directory arrive in *Unsorted* and can be filed, tagged and set, but neither
renamed nor removed. The groups of the directory are tags you cannot change.
A click selects a server; ⌘-click adds or removes one, Shift-click a range, and
from the keyboard Space marks and ⌘A takes all. *Select all* takes every server
listed and then reads *Deselect all*. The selection is moved, tagged or deleted
together, then let go. In the forms, lists of options open with a click,
Space or an arrow, and typing reaches an option.

Tags are typed one at a time: Return or a comma makes a chip, taken off by its
cross, and the tags already used are proposed. For several servers, a chip says
how many carry it; given again, it goes to all of them.

A folder takes tags too: everything in it carries them, folders below included.
The forms of its content show them apart, and they are taken off on that folder
alone.

### Settings

Account, port, jump hosts, key file, order of the sign-in methods, delegation of
the ticket, [agent forwarding](#agent-forwarding), warning colour and the
[sensitive](#synchronized-input) mark are set on a server or on a folder, each
inherited on its own. What is typed wins, then the server, its folder, the folders above,
`~/.ssh/config`, then the usual value. `none` as jump hosts goes directly, and as
key file offers none. A method the SSH configuration cuts stays cut, inherited
delegation reaches the destination only, and a jump host set on a folder does not
apply to that jump host itself.

A server is designated by its name; when several bear it, by its path, such as
`Production/Web/front` or `/front` at the top. The full name of a discovered
server always designates it. An address and port typed by hand that are those of
a single server of the inventory take its settings. The SSH configuration is asked
about the address of a manual server, and about the name of a linked one.

A warning colour shows on the tab, in a band above the terminal and in the list,
with the name of the folder, however the server was opened. A tab of several panes
shows one chip for each colour present, and each coloured pane its own band.

### Search, views and filing

The search takes words, all of which must be found, and `tag:`, `folder:`,
`source:manual`, `source:discovered` and `access:unverified`; `-` excludes, and
quotes keep spaces, as in `folder:"Web servers" -tag:old`. *Save the view* keeps
what is listed.

*Filing rules* place a discovered server in a folder when it arrives: those of a
directory group, picked in a list, or those whose name matches a pattern (`*`,
`?`), the first rule that fits winning. The form says which servers match. The
list of rules shows what each looks at, where it files and how many servers it
matches. Rules are selected like servers, to be removed, raised or lowered
together; one at a time is edited (double click or Return). Saving a rule files
at once the unsorted servers it fits. When a rule added or changed also fits
servers filed elsewhere, SGKterm lists them and moves them only if you confirm.
Otherwise a server filed does not move; *File unsorted servers*, offered when a rule fits one still waiting, files those
you put back or that a removed or reordered rule left there.

A manual server naming a discovered one is listed under *Duplicates*. Merged, the
discovered server takes its folder, tags and settings and answers to its name;
only the server keys of the directory are then trusted.

### Import

*Import…* reads a file you provide, into the folder shown, and says what it will
add, what it refuses and what it leaves aside before doing anything. Servers
already there, same name in the same folder, are left as they are. No secret is
read.

`~/.ssh/config` (the file chooser of macOS shows hidden folders with ⇧⌘.): its
servers stay **linked**, and are read from it at each connection. Any other SSH
configuration is **copied**: address, account, port, jump hosts, first key file,
sign-in methods, refused delegation and agent forwarding.

A CSV file in UTF-8, separated by `,` or `;`, whose first line names its columns,
in any order; only `name` is required, and is the address when none is given:

```csv
name,address,port,account,folder,tags,jump_hosts,key_file
front,front.example.org,22,deploy,Production/Web,web|critical,gateway,
gateway,192.0.2.10,,,Production,,,~/.ssh/id_ed25519
```

`folder` is a path under the chosen folder, `tags` are separated by `|` and
`jump_hosts` by `,`, between quotes when the file is separated by `,`. Files are
at most 4 MiB and 20,000 servers.

## Command palette

⌘K (Ctrl+Shift+P on Linux), the *View* menu or the magnifying glass of the bar open one
search over the commands, with their shortcuts, the folders and tags, the servers,
the workspaces, the snippets, the tunnels and the themes. Every word typed must be found in a line: its
name or what it says, the address, folder and tags of a server, the tags of a
snippet, or the kind of the line. The text of a snippet is not searched. The
closest names come first.

Return or a click does what the line stands for; opening the palette does nothing,
and Escape, the same shortcut or a click beside it close it. A command runs, a
server opens in a new tab, or in the empty pane that has the keyboard, and a
workspace opens its tabs. A snippet and a tunnel only lead to their
[panel](#side-panels), where nothing is sent nor started yet; a theme to the choice of themes, where it shows
and is kept only once applied. Only the commands that apply to the focused
terminal are listed.

## Window

One bar tops the window; on macOS it takes the place of the title bar, moves the
window when dragged by a free part and does on a double click what a title bar
does. It holds the logo, which opens the [home page](#inventory), the tabs and
**+** for a local terminal, then, for a tab of several panes, the *Sync* button of
[synchronized input](#synchronized-input), the search, the snippets, the tunnels,
the [files](#files) and the Kerberos ticket, which says how long it has left and turns orange in its last hour
and red once ended. Pointed at, each button says its name and shortcut. When tabs
have no room for all, those in sight hold the one shown and a button lists the
others, with how many they are; another tab than the one shown has its cross when
pointed at. The workspaces and the quick
connection are in the menus, the palette and under their shortcuts.

The icons are those of [Lucide](https://lucide.dev), copied in
`crates/sgkterm-app/assets/icons` with their licence, which also names those drawn
for this project.

## Text fields

Fields edit as those of the system do: drag or Shift-click to select, double-click
for a word, triple-click for everything, Option with the arrows or Backspace to
walk or erase by words (Control on Linux), Command-Z and Shift-Command-Z to undo
and redo. A right click offers cut, copy, paste and select all. What a field that
hides its text holds can be selected and replaced, never copied or cut, and
nothing of it is kept to be undone.

On Linux, which lays out no bar of menus, the button at the start of the bar opens
the same menus as those of macOS.

Where the desktop draws no title bar, as GNOME under Wayland, the bar also
carries the buttons of the window, at the ends where the desktop places them.
Dragging a free part of the bar moves the window, a double click maximizes or
restores it, a right click opens the menu of the desktop for it, and its sides and
corners resize it.

## Opening several servers

*Open all* opens every server of a folder, those of the folders it holds included,
or every server carrying a tag, its folders' tags and the groups of the directory
counting too. It is a line of the [palette](#command-palette) (`all`, or the name of
the folder or tag), a button of the [home page](#inventory) while a folder is
shown, and the menu of a right click on a folder, in the list or on its card, or of
a tag in the description of a server.

For these, as for several servers selected on the home page, a question comes
first: *Group in panes* puts them in as many new tabs as the window needs, as
[panes](#panes); *One tab each* gives every server its own. Above 8 servers a
stray Return opens nothing; above 64, nothing opens.

## Panes

A tab holds up to 16 terminals. ⌘D divides the focused pane side by side, ⇧⌘D top
and bottom. The new pane connects nothing yet: it offers the same server again
(Return), a local terminal, the home page, a quick connection, or the panes of
another tab; Escape closes it, unless nothing else is left. While it has the
keyboard, a server chosen anywhere goes into it. *Open beside*, in the quick connection and in the inventory, puts a
server next to the focused pane at once. A pane is never made smaller than 20
columns by 5 rows. ⌃⌘ and the arrows walk from pane to pane, and the lines between
them are dragged with the mouse. While every pane holds as much of the tab as the
others, adding or closing one keeps it so: a grid is tiled again, and other
divisions keep their places. Sizes set by dragging are left alone until *Even out
the panes*, in the menu of a right click, the *Pane* menu and the palette. A
terminal takes a new size once it stops changing, screen and program together, and
never fewer than 20 columns: what a narrower window cannot show is hidden. The
line the cursor is on is not rewrapped but cut at the edge, for the shell that
wrote it writes it again; so no pieces of prompts are left behind. A session that ends normally closes its pane; ⌘W
closes the focused one, and ⇧⌘W the whole tab, after asking when it still runs
several sessions. ⌥⌘T, also in the menu of a right click and the *Pane* menu,
moves the focused pane to a tab of its own, beside the one it leaves; its session
goes on, and synchronized input stops, as whenever another tab is shown.

A tab follows the pointer while dragged. Along the bar, it changes places; let go
on a side of a pane of the tab shown, its sessions move there, and on an empty
pane, they take its place. A click shows a tab. A tab of several panes is called
after them, such as `web1 ×2, db`. A right click on a tab offers to
open one, divide it, synchronize its input, save it as a workspace and close it;
the *Pane* and *Tools* menus, and the buttons of the [bar](#window), give the
same screens without a shortcut.

Opening many servers at once takes turns: four connections at a time, so that a
jump host is not refused them. A password kept in the vault is tried by one
connection at a time for an account name; once one is refused, the others ask
instead of sending theirs, so that an outdated password does not lock the account.
A question waits in its pane, and the tab shows `?`.

A server may open nothing of its own in a session: every channel it asks for
(display, connection to this computer) is refused, as is the agent unless the
session [lends it](#agent-forwarding).

## Synchronized input

⇧⌘I, or the *Sync* button the [bar](#window) shows for a tab of several panes,
repeats what you type or paste in a participating pane to every participating
pane of the tab: **passwords included**, as SGKterm cannot tell what a program asks.
It is off by default, never saved, and stops when another tab is shown or the
computer sleeps. A banner stays in sight, and each pane says whether it takes
part; ⌥⌘I, or the menu of a right click, takes the focused pane out of it or back
in, while there is synchronized input. The mouse, the wheel and
the answers to SGKterm's own questions are never repeated.

A pane that asks something, has not reached its shell or whose session ended
leaves, and does not come back by itself; neither does a new pane join. A
*sensitive* server, marked in the inventory, takes part only once ticked in a
question, each time. A paste holding a line break, even a last one, is confirmed
before it goes to several panes. A server reached from the shell of a pane, or
typed by an address the inventory does not know, is not recognised as sensitive.

## Workspaces

⇧⌘O lists the workspaces. *Save this tab* keeps its panes and where each came
from, under a name; *Open* opens them again in a new tab. A server of the inventory
is followed when renamed or moved; one that is gone gets a pane saying so. Nothing
else is kept: no secret, no history, no synchronized input. They are in
`workspaces.toml`.

## Side panels

The snippets, the tunnels and the files open in a panel at the right of the
terminals, one at a time, which stays while you work: the terminals narrow beside it, and in a window
too narrow to leave them 20 columns it goes over them. Its button in the
[bar](#window) opens and closes it. Its shortcut or menu entry opens it with the
keyboard, gives it the keyboard back when a terminal has it, and closes it when it
already has it. Escape returns the keyboard to the terminal; the cross, ⌘W while the
panel has the keyboard, and the home page close it.

A paste of several lines, in a program that does not ask to be told of pastes, is
shown and confirmed before it is sent. When a program writes to the clipboard
(OSC 52), its terminal says so until something is typed there.

## Snippets

⇧⌘S opens the [panel](#side-panels) of the snippets, by folder, searched by words,
`tag:name` and `folder:a/b`. Each shows its command, coloured, with buttons to
execute, insert, copy, edit and, pressed twice, remove it; the chosen one shows
all its lines. Return inserts the chosen one in the focused terminal, or in the
synchronized panes, without a last Return; ⌘Return executes it; both give the
keyboard to the terminal, the panel staying open. ⌘N writes a new one, ⌘E edits it
and ⌘⌫, twice, removes it. In its text, of several lines, ⌘Return saves. The
colours only help reading: what is sent is the text as written. Copying puts in the
clipboard what would be sent, or the text as written when it has variables.

`{{name}}` asks for a value before sending, `{{name:value}}` proposes one,
`{{name|secret}}` hides what is typed and never keeps it, and `\{{` writes braces
that would otherwise be read; anything else between braces stays as written. Values
are inserted **as typed**, without protection for the shell. A secret sent to a
terminal may show there and stay in the history of the server.

Inserting several lines in a program that does not ask to be told of pastes would
run them: SGKterm asks first. In synchronized panes, any line break, and the Return
of an execution, is confirmed. Snippets are kept in clear in `snippets.toml`.

## Tunnels

The tunnels button of the bar, or ⇧⌘T, opens the [panel](#side-panels) of the
tunnels; the button shows how many are open, and `?` when one asks something. Each
tunnel has its mark, where it stands, and buttons to start or stop it, edit it and
remove it. A question of its connection appears on the panel when the panel has the
keyboard; otherwise a button of its line answers it, so that nothing comes over a
terminal being typed in. A tunnel goes through a server of the
inventory or a destination: **local** (a port of this computer to a destination seen
by the server), **remote** (a port of the server to a destination seen from here) or
**dynamic** (a SOCKS 5 proxy on this computer). The forwardings of `~/.ssh/config`
are listed too. None starts on its own.

Each tunnel has a connection of its own, with the same route, host keys, sign-in
methods and vault as a session, and never delegates the ticket. It listens on the
loopback; another address is typed, and confirmed at each start, since anyone
reaching it can use it without authentication, as any program of this computer can
use a local port or the proxy. A remote tunnel also depends on the `GatewayPorts`
setting of the server. Tunnels stay open while the vault is locked, and stop when
SGKterm quits.

The connections relayed by one tunnel share its SSH connection: a slow one slows
the others, and one that takes nothing for 15 seconds is closed. Until then, the
others wait; with several such connections at once, the wait adds up (about 35
seconds measured with five). They are kept in `tunnels.toml`.

## Files

⇧⌘F (Ctrl+Alt+Shift+F on Linux), the folder of the [bar](#window), the *Tools*
menu, the palette or a right click on a terminal opens the [panel](#side-panels)
of the files of the server of the focused pane, read over SFTP on one more channel
of its session. Nothing is asked of a server before you ask: another pane shows
what you browsed there, or a button. A double click or Return enters a folder or a
link; ⌫ or the arrow goes to the folder above, the house to the folder of the
account, and the circular arrow reads the folder anew. A line pointed at says its
permissions and how long ago it changed.

A server is not trusted: a list stops at 20,000 names, 2 MiB of names or
30 seconds and says it is partial; a name no file may bear is left out, and what
would reorder or colour the text is not shown.

Files and folders are fetched and sent by button or right click, and files dropped
on the panel from the desktop are sent. One transfer runs at a time per session;
nothing is replaced, resumed or started without your answer, and a folder is
counted before it is copied. A right click also deletes (after
a question: there is no way back), copies and pastes on the same server, renames
and makes a folder. *Edit*
opens a private copy in the program of the system and sends each save back, unless
the file of the server changed meanwhile. A button goes to
the folder the shell announces. Files cannot be dragged from
the panel to the desktop.

## Settings of a server

A server or a folder also carries these, inherited as the other settings; all are
off unless you set them.

| Setting | Effect |
|---|---|
| Commands on opening | Typed in the shell when it opens, from the top folder down to the server; `none` cuts those above |
| Offer the kept password to `sudo` and `su` | Offered in a banner under the terminal at their prompt and no other, sent only on ⌘↩ (Ctrl+↩ on Linux) or a click; the vault panel can turn it on everywhere, and a folder or server set to *No* stays off |
| Resume in `tmux` | Reopening the server joins its `tmux` session again |
| Record the session | Output only, as text or as an asciicast to replay, in files you alone read; it may hold secrets |
| Proxy | `socks5://` or `http://`; its password is kept in the vault, never in the address |

## Running a command on several servers

A right click on a folder or a tag runs one line on each of its servers, 50 at
most, without a terminal, and gathers what they answer. Sensitive servers are
named in a confirmation, and no question of a server is answered for you.

## Synchronizing files

The menu of the application writes the inventory, the snippets, the settings and,
if you ask, the vault, encrypted under a passphrase, to a folder you choose, for
example one that iCloud Drive or Google Drive keeps the same on your computers, and
takes them back on another computer. Nothing moves
without that command unless you tick *Synchronize automatically*, off by default:
the key of the folder is then kept on the computer, changes are sent within
seconds and received at the next start. Tickets never travel, and there is no
merge: a file changed on both sides is yours to choose, the other one being kept.

## Pictures

A program writing the iTerm2 sequence (`imgcat` and others) draws PNG, JPEG and
GIF pictures in the terminal; Kitty and Sixel are not read.

## Shortcuts

*Shortcuts…*, in the *SGKterm* menu or a right click in a terminal, lists every
command. Return or a double click, then the new chord, changes one; Backspace
removes it, and a button gives the defaults back. A chord of another command is
taken from it only once confirmed. Refused are the chords the programs of a
terminal need (on macOS, ⌘, Control-Tab or a function key is required; on Linux,
Super, Control with Shift or Alt, or a function key) and those the tab ranks and,
on macOS, the lists read: ⌘ and a digit, ⌘↩, ⌘E, ⌘⌫ and ⌘A. Only your changes are
written, in `shortcuts.toml`, apart for each system.

Letters are those printed on your keyboard. Defaults typed with other signs move to
the same keys on other layouts, and follow a change of layout. These are the
defaults:

| macOS | Linux | Command |
|---|---|---|
| ⌘T | Ctrl+Shift+T | New tab |
| ⌘N | Ctrl+Shift+N | Quick connection |
| ⌘K | Ctrl+Shift+P | Command palette |
| ⌘W | Ctrl+Shift+W | Close the pane |
| ⇧⌘W | Ctrl+Shift+Alt+W | Close the tab |
| ⌘D | Ctrl+Shift+D | Divide side by side |
| ⇧⌘D | Ctrl+Shift+E | Divide top and bottom |
| ⌥⌘T | Ctrl+Shift+Alt+D | Move the pane to a new tab |
| ⌃⌘ and arrows | Ctrl+Shift+arrows | Next pane that way |
| ⇧⌘I | Ctrl+Shift+I | Synchronized input |
| ⌥⌘I | Ctrl+Shift+Alt+I | Leave the pane out of it, or take it back |
| ⇧⌘O | Ctrl+Shift+Alt+O | Workspaces |
| ⇧⌘S | Ctrl+Shift+S | Snippets |
| ⇧⌘T | Ctrl+Shift+Alt+T | Tunnels |
| ⌘O | Ctrl+Shift+O | Home page and inventory |
| ⇧⌘K | Ctrl+Shift+K | Kerberos ticket |
| ⌥⌘→ or ⌃Tab | Ctrl+PageDown or Ctrl+Tab | Next tab |
| ⌥⌘← or ⌃⇧Tab | Ctrl+PageUp or Ctrl+Shift+Tab | Previous tab |
| ⌘1 to ⌘9 | Super+1 to 9 | Tab of that rank, 9 being the last; the digit keys also without Shift |
| ⌘, | Ctrl+Alt+, | Settings |
| ⌥⌘, | Ctrl+Shift+Alt+K | Shortcuts |
| ⌘C, ⌘V | Ctrl+Shift+C, Ctrl+Shift+V | Copy, paste |
| ⌘X | Ctrl+Shift+X | Cut, in the text of a snippet |
| ⌘F | Ctrl+Shift+F | Search the terminal and its history |
| ⌘G, ⇧⌘G | Ctrl+Shift+G, Ctrl+Alt+G | Next occurrence above, below |
| ⌘-click | Ctrl-click | Open the link |

A right click in a terminal offers most of these commands. When a program follows
the mouse, hold Shift to get the menu or to select. Leaving a shell closes its
pane, and the tab with the last one.

## Search and links

The search starts from the newest line. Return goes up, Shift+Return down, Escape
closes the bar; the occurrence reached stays selected, ready to be copied. The case
counts only when the text looked for has an upper case letter.

Holding ⌘ over an address underlines it and shows, at the bottom, where it really
leads, also for links whose text says something else (OSC 8). Only `http`, `https`
and `mailto` addresses are opened, and none with an account before the server
name. Spaces, controls and characters outside ASCII are written in percent form,
so that nothing looks like what it is not.

## Vault and keys

The Security menu opens the vault, locks it, changes its master password, starts
it over, and lists the keys of `~/.ssh`.

When a connection asks for a password or a passphrase, the dialog offers to create
or unlock the vault, then to remember the secret. A secret is kept only once it has
proved right, and a kept password answers only a prompt asking for the password of
the account, never a one-time code. The vault never opens by itself; it locks
before the computer sleeps and after 15 minutes without activity in the
application. While a secret is typed in a dialog, macOS secure input keeps other
programs from reading the keyboard.
Its file is `vault.toml`, next to `settings.toml`; the format is in

The list of the vault also adds, changes and forgets passwords. A password added
without a server is the `sudo` password of that account name: it is offered at
`sudo` on any server that has none of its own, and never used to log in.

The master password is changed from the list of the vault or from the Security
menu, and the current one is asked for. This also changes the key of the vault and
turns Touch ID off, so that an older copy of the file opens nothing added
afterwards; that copy still opens with the old password.

A forgotten master password cannot be recovered. "Forgotten password?", where the
vault is opened, or "Start the vault over" in the Security menu, warns and then
creates an empty vault. The former file is kept beside it as
`vault.previous.toml`, still sealed by its password; only the latest one is kept.
To go back to it, quit SGKterm and give it the name `vault.toml` again.

On a Mac with Touch ID, the list of the vault can let a finger open it. This is off
by default, and the master password always works; after adding or removing a
fingerprint, disable Touch ID and enable it again. The Secure Enclave key is not
tied to the application: a program of your session that reads the vault file can
show a Touch ID request of its own, and answering it gives that program the vault.
Only confirm requests you started yourself. Disabling Touch ID asks for the master
password and changes the key of the vault, so that an older copy of the file opens
nothing added afterwards.

The keys list copies a public key, or creates an Ed25519 key, never replacing a
file.

## Themes

The View menu, or a right click, opens the list of themes. The highlighted theme
shows at once, and Apply keeps it. One theme is used at all times, unless the box
following the appearance of the system is ticked (Space): one theme is then chosen
for its light appearance and one for its dark one. SGKterm ships three dark and
three light themes, with a tested contrast.

The Import button takes `.itermcolors` files: each is copied to the `themes`
folder next to `settings.toml`, and the choice is kept in `themes.toml`. The Delete
button, or the Delete key, asks twice then removes the kept copy of an imported
theme. The colours of an imported theme are applied as they are; when its text is
hard to read, dialogs and the tab bar keep the default colours.

## Settings

`settings.toml` is read from `~/Library/Application Support/SGKterm` on macOS and
`~/.config/sgkterm` on Linux; *SGKterm Dev* reads `SGKterm Dev` and `sgkterm-dev`.
*Settings…*, in the SGKterm menu, changes all of them; it has no shortcut unless
you give it one. Only what you change is written, and the comments of the file
stay; a file that cannot be read is said so and left alone. A new language
applies at the next start, a new history to new terminals, the rest at once. The Kerberos configuration of
SGKterm is apart, in *Security* → *Kerberos configuration…*. All settings are optional:

```toml
history_lines = 3000     # lines kept above each terminal, at most 100000
language = "fr"          # "en", "fr" or "es"; the system's by default
option_as_meta = false   # macOS: Option sends Meta. Elsewhere Alt always does
ticket_delegation = "never"  # or "trusted-servers"
# kerberos_ca_file = "/path/ca.crt"  # authority of the realm, for one-time codes
# notify_after = 30      # seconds: tell when a longer command ends, off by default
# shell_marks = false    # with notify_after: type nothing, your shell already signals

# [[highlight]]          # words coloured in the terminal, 32 at most
# text = "ERROR"
# colour = "red"         # red, green, yellow, blue, magenta, cyan
```

`notify_after` needs a shell that marks its commands (`OSC 133`). With
`notify_after` set, SGKterm types one line saying so in each new bash or zsh
terminal, local or remote, changing no file and showing nothing of it.

SGKterm keeps in the same folder what you chose about your ticket (`ticket.toml`,
without any secret), the realm and directory (`directory.toml`) and the discovered
servers (`inventory.toml`, which names servers of your realm in clear). What you
make of the inventory is in `organisation.toml`, written by your actions alone and
by the filing rules; a damaged one is left as it is, and an import first copies it
to `organisation.toml.before-import`. It stays readable by the
previous version of SGKterm until a sensitive mark or an agent forwarding is
set. `workspaces.toml`, `snippets.toml`, `tunnels.toml` and `shortcuts.toml` follow the same rule: a
damaged or newer file is left as it is.

The window opens as it was left when SGKterm last quit: its size, its place, its
screen and full screen (`window.toml`). It is made to fit a screen that got
smaller, and centred on the main one when its own is gone.

## Log

SGKterm keeps a small log on the computer, in `~/Library/Logs/SGKterm` on macOS
and `~/.local/state/sgkterm` on Linux: when it started and was quit, the kind of
each connection or directory failure, the files it could not read and where it
stopped on a fault. No name of a server or an account, no secret, nothing typed
and nothing from a terminal is written, and nothing is ever sent. It stays under
512 KB; *Tools ▸ Show Logs* shows it.

## CI, merging and releases

Every pull request runs the checks on Linux and macOS. The FreeIPA check installs
its server only for a change of how SGKterm talks to it
(`scripts/freeipa-needed.sh`) and succeeds at once otherwise. Both can also be started by
hand, from the Actions tab or with `gh workflow run`. The main branch only takes
a pull request whose checks passed.

Renovate is the only dependency manager; Dependabot stays disabled.

release-please opens the release pull request; choose *Approve workflows to run*
on it to start its checks. Releases stay drafts, and nothing is signed nor
published by the CI.
