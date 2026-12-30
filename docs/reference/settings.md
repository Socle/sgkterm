# Settings and files

## Where files are

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/SGKterm` |
| Linux | `~/.config/sgkterm` |

A trial build, *SGKterm Dev*, uses `SGKterm Dev` and `sgkterm-dev`.

## Settings file

*Settings…* (⌘, on macOS, Ctrl+Alt+, on Linux; also in the *SGKterm* menu) gathers
the settings in one page, by category: General, Appearance, Terminal, Keyboard,
Security, Kerberos, Advanced. A search field above the categories finds a setting
by name. The page writes `settings.toml`; you can also edit the file.

![Security: the lock of the vault, the delegation of the ticket and the buttons to the vault and the keys](../images/settings-security.png)

- Only what you change is written; your comments stay.
- A file that cannot be read is reported and left alone.
- A new language applies at the next start, a new history length to new terminals,
  the rest at once.
- The Kerberos configuration of SGKterm is separate: *Security* → *Kerberos
  configuration…*.

All settings are optional:

```toml
history_lines = 3000     # lines kept above each terminal, at most 100000
language = "fr"          # "en", "fr" or "es"; the system's by default
option_as_meta = false   # macOS: Option sends Meta. Elsewhere Alt always does
ticket_delegation = "never"  # or "trusted-servers"
# ssh_agent = "~/.ssh/agent.sock"  # agent used before SSH_AUTH_SOCK; a path, ~/ path or "none"
# kerberos_ca_file = "/path/ca.crt"  # authority of the realm, for one-time codes
notify_after = 30        # seconds: tell when a longer local command ends; 0 never
# notify_after_ssh = 30  # the same on servers; absent by default
# follow_server_commands = true  # type the line that follows commands on servers
# shell_marks = false    # your shells already signal their commands: change nothing
lock_after = 15          # minutes without activity before the vault locks; 0 never
# font = "Menlo"       # family of the font of the terminals; JetBrains Mono NL by default
# font_size = 14       # size of the text of the terminals only, in points: 8 to 40; 14 by default

# [[highlight]]          # words coloured in the terminal, 32 at most
# text = "ERROR"
# colour = "red"         # red, green, yellow, blue, magenta, cyan
```

`ssh_agent` is the socket of the SSH agent SGKterm asks for keys, and lends where
[agent forwarding](connecting.md#agent-forwarding) is on, when nothing more precise
says: an absolute path, a path under `~/`, or `none` for no agent. Without it, the
agent is `SSH_AUTH_SOCK`, which an application opened from the Dock or the Finder
takes from the system, not from your terminal: an agent of a password manager is
not seen. The *SSH agent (socket)* field of the settings window writes it.

Telling when a command ends, going from one command to another and copying the
last output need a shell that marks its commands (`OSC 133`). SGKterm makes
local bash and zsh terminals do so, changing no file and showing nothing of it:
it types one hidden line in bash, and nothing in zsh. On servers it does this
only when asked, by typing that line, which bash then takes out of its history:
tick *Follow the commands of servers* (`follow_server_commands`). Never said,
they are followed when `notify_after_ssh` is set.

`lock_after` is the time without activity in SGKterm after which the vault
locks by itself (15 minutes by default, one day at most). `0`, or an empty field
in the window, turns it off: the vault then stays open until you lock it, quit,
or the computer sleeps, which locks it whatever this says.

## Other files

| File | Content |
|---|---|
| `organisation.toml` | Your folders, servers and tags; written only by your actions and filing rules |
| `inventory.toml` | Discovered servers; **names servers of your realm in clear** |
| `directory.toml` | Realm and directory |
| `ticket.toml` | Your choices about the ticket, no secret |
| `workspaces.toml`, `snippets.toml`, `tunnels.toml`, `shortcuts.toml` | The matching features |
| `recent.toml` | Recent destinations, in clear |
| `known_hosts` | Server keys you accepted |
| `vault.toml` | The vault |
| `vault.places.toml` | Folders, servers and accounts that have a kept password, **in clear**, never a password |
| `themes.toml`, `themes/` | Chosen and imported themes |
| `window.toml` | Size, place, screen and full screen of the window |

- A damaged or newer file is left as it is.
- An import first copies `organisation.toml` to `organisation.toml.before-import`,
  and `snippets.toml` likewise if it changes it.
- `organisation.toml` stays readable by the previous version until a sensitive
  mark or agent forwarding is set, a filing rule names several groups, a tag
  rule exists, variables or several commands are set, a server you added waits
  in *Unsorted*, or an identity exists or is named.
- The window reopens as it was; if its screen is gone or smaller, it is fitted and
  centred.
- One instance at a time uses a folder: a second one says so and leaves.

## Synchronization

The application menu writes the inventory, snippets, settings and, if you ask, the
vault, encrypted under a passphrase, to a folder you choose (for instance one that
iCloud Drive or Google Drive keeps the same on your computers), and reads them back
on another computer.

- Nothing moves without that command, unless you tick *Synchronize automatically*
  (off by default). The folder key is then kept on the computer, changes are sent
  within seconds and received at the next start.
- Tickets never travel.
- A file of the folder that this version cannot read, typically written by a newer
  one, is neither received nor written over: yours is kept and you are asked to
  update SGKterm. Version 0.1.0 has no such check, so update every computer before
  synchronizing changes made by a newer version.
- There is no merge: for a file changed on both sides, you choose one; the other
  is kept.
