# SGKterm user guide

SGKterm is an SSH client. It keeps your servers in one place and signs you in,
with Kerberos if you have it.

Shortcuts are written macOS / Linux. You can change them in *Settings…* → *Keyboard* (or *Shortcuts…*).
A right click shows what you can do with almost anything. The shortcuts your system
gives its windows work here too (full screen, minimize, hide); the *Window* menu
lists them, and *Shortcuts…* changes them.

## Connect to a server

1. Press ⌘N / Ctrl+Shift+N.
2. Type `account@server`. Add `:port` if needed.
3. Press Return.

SGKterm tries your Kerberos ticket, then your SSH keys, then asks for a password.

The first time, you may be asked to accept the server's key. If a known key has
changed, SGKterm refuses to connect; replace the key only if you know why it
changed.

SGKterm reads `~/.ssh/config` and never changes it. Some options are not
supported, such as `ProxyCommand`.

**It does not work?** Use *Diagnose Connection…* in the *Tools* menu. It shows
each step. *Copy report* hides names and addresses; read it before you share it.

## Keep your servers

Press ⌘O / Ctrl+Shift+O to open the home page.

- Add servers one by one, or use *Import/Export…* (SSH config, CSV file, or a
  file exported from SGKterm).
- Put them in folders and add tags. Right click a folder to make one inside it,
  change it or delete it. Deleting it asks what becomes of its servers and
  filing rules.
- Set the account, port or jump host (*Go through*) on a folder: its servers use
  it. *Choose…* picks a key file.
- Give a folder a warning colour, so you notice where you are.
- Mark a server *sensitive* to be asked before acting on it with others.

If you have a Kerberos ticket and a FreeIPA or Active Directory realm, SGKterm
finds your servers by itself. New ones arrive in *Unsorted*.

Press ⌘K / Ctrl+Shift+P to search everything: servers, commands, themes.

## Share or back up

*Import/Export…* → *Export…*: tick the folders, rules and snippets to write.
Passwords and keys are never written. For a backup, also tick accounts, commands
and saved views.

To read such a file, choose *Import…*. It shows what is already there, and takes
commands or jump hosts from the file only if you tick them.

## Passwords and tickets

- **Ticket:** press ⇧⌘K / Ctrl+Shift+K to see it or get one. Opening a server of
  the directory without a valid ticket asks for one first, once for all the
  servers of a group: they connect when you have it. *Continue without ticket*
  tries your keys or a password, *Close* leaves them unopened (press a key in a
  pane to try again). A server that does not answer is not asked a ticket for:
  its pane says so.
- **Vault:** it keeps passwords, encrypted. It opens when you ask, or proposes to
  when a connection needs a secret, and locks on sleep or, by default, after 15
  minutes without activity (a setting, which can be turned off).
- **For a folder or a server:** the *Access* tab of its window keeps a password
  for the account of the *Connection* tab.
- **To log in,** keep the password with an identity, a folder or a server (see
  *Identities* in the reference): it goes into the vault, and it answers `sudo` too.
- **A different password for `sudo`:** *Security* → *Vault…* → *Add a sudo
  password…* (or the button of the banner under a terminal where `sudo` asks for a
  password that nothing keeps). Give the account name, and choose where it is
  offered: on every server, or on the tags and servers you pick. It is never used
  to log in.
- **Add an identity from the vault:** *Add an identity…* opens the usual window of an
  identity, for a folder or a server. *Edit…* on a line of the vault opens the window
  of its identity, folder or server.
- **A lost master password cannot be recovered.**

## Kerberos configuration

Only needed when this computer has no suitable `krb5.conf`. *Security* →
*Kerberos configuration…* opens a text read before that of the computer, with
templates for FreeIPA and Active Directory (replace the example names).

- *Certificates…* adds the certificates of your realm: *Add* reads a file,
  *Download* asks a FreeIPA server, *Read directory* uses your ticket. Compare
  the fingerprint with the one your administrator gives, above all after a
  download, which nothing protects. Write `@cert:name` in the text where a
  certificate is meant.
- A warning is shown before saving when the text names a file by its path, or
  moves the ticket cache (`default_ccache_name`): terminals and other programs
  do not read this text.
- *The computer alone* leaves your text aside on this computer.
- A configuration coming from another computer is not used until you open this
  window and agree.

## Work with terminals

| To do this | macOS | Linux |
|---|---|---|
| New local terminal | ⌘T | Ctrl+Shift+T |
| Split side by side | ⌘D | Ctrl+Shift+D |
| Split top and bottom | ⇧⌘D | Ctrl+Shift+E |
| Close a pane | ⌘W | Ctrl+Shift+W |
| Search the output | ⌘F | Ctrl+Shift+F |
| Previous command | ⌘↑ | Ctrl+Shift+PageUp |
| Next command | ⌘↓ | Ctrl+Shift+PageDown |
| Copy the command | ⌥⌘C | Ctrl+Alt+Shift+X |
| Copy its output | ⇧⌘C | Ctrl+Alt+Shift+C |
| Larger terminal text | ⌘+ | Ctrl+Shift++ |
| Smaller terminal text | ⌘- | Ctrl+Shift+- |
| Usual terminal text size | ⌘0 | Ctrl+Shift+0 |
| Open a link | ⌘-click | Ctrl-click |
| Select the output of a command | ⌘-triple-click | Ctrl-triple-click |
| Full screen | ⌃⌘F | F11 |
| Close the window | — | Alt+F4 |

- **Go through the history:** with the wheel, or with the bar on the right edge,
  there as soon as lines have left the screen. Drag it, or click above or below
  to go there.
- **Type in several panes at once:** ⇧⌘I / Ctrl+Shift+I. Careful: passwords are
  repeated too.
- **Save a layout:** *Workspaces* (⇧⌘O / Ctrl+Shift+Alt+O).
- **Reuse commands:** *Snippets* (⇧⌘S / Ctrl+Shift+S). Write `{{name}}` where a
  value should be asked.
- **Tunnels:** ⇧⌘T / Ctrl+Shift+Alt+T. None starts by itself.
- **Run one command on many servers:** right click a folder or a tag, then
  *Run a command*.

## Work with an AI agent

Right-click a terminal, **Share with an agent**: your agent (Claude Code, Codex,
Cursor, or another speaking MCP) reads that pane and proposes commands you insert
or execute. **Share the whole tab** does it for every pane. The first time,
SGKterm asks, then **Settings → Agents** connects your agent in one click. See
[AI agents](reference/agents.md).

## Pictures

SGKterm shows the PNG, JPEG and GIF pictures that a program sends it with the
[iTerm2 sequence](https://iterm2.com/documentation-images.html). It has no
command of its own for that, but one line does it, on your computer or on a
server, with nothing to install:

```sh
printf '\033]1337;File=inline=1:%s\a' "$(base64 < picture.png | tr -d '\n')"
```

To keep it at hand, make a snippet (⇧⌘S / Ctrl+Shift+S) of it, with
`{{file}}` in place of `picture.png`: the file is asked each time. Put a path
holding spaces between quotes. Within `tmux`, the picture is not shown unless
`tmux` lets such sequences through. Sixel and the kitty graphics protocol are not
read.

## Files

Press ⇧⌘F / Ctrl+Alt+Shift+F to see the files of the current server.

- Drop files on the panel to send them.
- Right click to fetch, send, rename, copy, delete or make a folder. On Linux,
  files and folders are sent apart: *Send…* and *Send a folder…*.
- *Edit* opens a file in your editor and sends it back when you save.
- **Deleting on a server is final.**

You cannot drag files from SGKterm to your desktop. Use the fetch command.

## Options for a server or a folder

All are off until you set them.

| Option | What it does |
|---|---|
| Commands on opening | Types your commands when the session opens |
| Variables | Asks the server to set them; it only sets those it allows. Not for secrets |
| Offer the kept password at sudo and su | Proposes it; you confirm with ⌘↩ / Ctrl+↩. If the vault is locked, the same key offers to open it. If it holds none, a banner under the terminal says so. With synchronized panes, one ⌘↩ fills each with its own |
| Resume in tmux on the server | Brings your session back when you reconnect. It stays on the server until you end it; a second tab on the same server shares it, and says so. Closing the tab or pane asks whether to end it (*Keep it* is the default); it is never ended when the connection is cut, nor while another client uses it |
| Record the session in a file | Saves the output. It may contain secrets |
| Proxy | Connects through a SOCKS 5 or HTTP proxy |

To offer a password at `sudo` on several servers at once, give it a scope in the
vault (*Add a sudo password…*, or *Edit…* on its line): every server, or the tags and
servers you choose. A server or folder set to *No* stays off.

On Linux, if SGKterm says there is no window to choose files, install
`xdg-desktop-portal` and the portal of your desktop, then log in again. For
notifications, install `libnotify` (`libnotify-bin` on Debian and Ubuntu).

## Updates

On macOS, SGKterm updates itself. On Linux, your package manager does, and
SGKterm only tells you that a newer version is served: in a band at the top of
the window, and once by a notification. It gives the command to run.

To know it, SGKterm asks `packages.sgkterm.com` with `curl`, a minute and a half
after it starts, then every twelve hours while it runs. The server sees your IP
address, as when your package manager asks it. Nothing else is sent, and nothing
is downloaded. *Check for Updates…* looks at once; untick *Check for Updates
Automatically* to stop it looking on its own.

## Use several computers

*Synchronize Configuration…* copies your servers, snippets and settings, encrypted,
through a folder you pick with *Choose…*. The vault goes only if you ask.
Tickets never go.

Pick a folder that another program keeps the same on your computers, for example
a new *SGKterm* folder in iCloud Drive or Google Drive. SGKterm does not connect
to these services itself.

- Nothing happens until you run it, unless you tick *Synchronize
  automatically*. Then your changes are sent within a few seconds, and changes
  from another computer are taken when SGKterm starts. SGKterm tells you when
  some are waiting.
- Once it is on, *Synchronize Configuration…* says so. *Change…* picks another folder or
  passphrase; *Turn off* stops it.
- To change the passphrase, use *Change…*, type the new one twice and tick
  *Replace what the folder holds*. Then do *Change…* on each other computer and
  type the new passphrase (without ticking that box).
- Choose a passphrase of at least 8 characters.
- Changes are **not merged**. If both sides changed, you choose which one to keep.
  The other is saved next to it.
- Restart SGKterm after receiving files.

## Settings

Everything you can set is in one page: ⌘, / Ctrl+Alt+, or **Settings…** in the
*SGKterm* menu. Categories are on the left; type to search them by the name of a
setting ("history", "lock", "font"…).

| Category | What you find |
|---|---|
| General | Language, updates |
| Appearance | Theme, font, text size of the terminals, highlighted words |
| Terminal | History, notice at the end of a command, Option key (macOS) |
| Keyboard | The list of shortcuts, under the headings of the menus, searched by name, menu or shortcut |
| Security | Time before the vault locks, delegation of the Kerberos ticket, and buttons to the vault, the keys and the master password |
| Kerberos | Authority of the realm, configuration, ticket |
| Advanced | SSH agent |

![The settings page on Appearance: theme, font, text size and highlighted words](images/settings-appearance.png)

- A form is written by **Save**, and also when you go to another category (a
  value that cannot be understood is said and keeps you where you are).
- **Appearance** shows what is chosen. *Choose…* opens the list of themes or fonts
  in the page; **Apply** or **Cancel** brings you back. The text size
  has − and +, and *Usual*; it only changes the terminals, not the menus.
- The commands of the *View* menu (*Themes…*, *Fonts…*, larger and smaller text)
  and *Shortcuts…* open this page on the right category.
- Typing in the page searches the categories: "history" shows *Terminal* only.

  ![Searching "history" in the settings](images/settings-search.png)
- The **Close** button, or Esc after clearing the search, leaves the page. A new language applies after a
  restart.

The window writes the file `settings.toml`, which you may also edit by hand:

- macOS: `~/Library/Application Support/SGKterm`
- Linux: `~/.config/sgkterm` (version 0.1.0 used `~/.config/sgkterm-dev` by
  mistake; the next version copies it on its first start and leaves it there)

```toml
language = "en"        # "en", "fr" or "es"
history_lines = 3000   # lines kept in each terminal
notify_after = 30      # tell me when a local command over 30 s ends; 0 never
# notify_after_ssh = 30  # the same on servers, off by default

[[highlight]]          # colour a word in the output
text = "ERROR"
colour = "red"
```

SGKterm tells you when a command of a local terminal longer than 30 seconds
ends. For servers, write a number of seconds in *Settings…* → *Terminal* →
*SSH*: it is off until you do. This also has SGKterm follow the commands of the
servers, which going from one to another needs. The system notification comes only when SGKterm
is behind another application; in front, the tab says it. macOS asks for the
right to notify: if you miss the question, allow it in *System Settings* →
*Notifications* → *SGKterm*.

In local bash and zsh terminals, and on servers once their delay is set, you can
also go from one command to the one before or after, the one reached being
highlighted, and copy
that command or what it wrote, those of the last one when none is highlighted, from the shortcuts above or the *Edit* menu.
Where this cannot work, a line under the terminal says why. With `tmux`, the
commands are not followed.
SGKterm prepares the shell by itself, without showing anything and without
changing a file. The bash that comes with macOS is too old for this: use zsh.
On a server, bash removes the line SGKterm types from its history; zsh leaves it
out only if it ignores lines starting with a space.

At such a prompt, a click in the command you are typing moves the cursor there,
on any of its lines when it was pasted or brought back from the history. After a
`>` prompt, the shell only lets the current line be edited.

Some programs ask to tell apart keys that a terminal usually confuses, such as
Shift+Enter and Enter, or Ctrl+I and Tab. SGKterm does it for them, without any
setting, and only while they ask. If Ctrl+C stops interrupting after such a
program died on a server, type `reset` and press Enter
([details](reference/terminals.md#keyboard)).

While a command runs, its tab shows a turning sign and the name of the session
(not with `tmux`). A tab you are not looking at shows `●` for new lines, `✓` or `✗` for a long
command that ended. Clicking the notification opens that terminal. The Dock icon also
bounces on macOS; on Ubuntu and KDE the icon is marked urgent. On servers,
check that your rules allow the line SGKterm types: it is not shown, and bash
removes it from its history.

The size of the text of the terminals (not of the windows and menus) is changed from the *View* menu, from *Settings…* → *Appearance*, or with the shortcuts above (8 to
40 points, kept in the settings). Themes are in the *View* menu. You can import iTerm2 themes.

## More

The [reference](reference/README.md) has the exact rules and limits.
