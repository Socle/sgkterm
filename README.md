# SGKterm

[![Sponsor on GitHub](https://img.shields.io/badge/sponsor-GitHub-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/chosroes)

A desktop SSH client for macOS and Linux that keeps your servers in one place and
signs you in, with Kerberos if you have it. In English, French and Spanish.

[Install it](#install), or
[build it from its sources](docs/development/building.md).

![The home page: folders and servers, production in its warning colour](docs/images/home.png)

## Features

### Connect

- Signs in with your Kerberos ticket, then your SSH keys, then a password.
- Reads `~/.ssh/config` and your known hosts, and never writes them. A server
  whose key changed is refused, until you replace its key yourself.
- Jump hosts, SOCKS 5 and HTTP proxies, tunnels, agent forwarding on request.
- *Diagnose Connection…* shows each step of a connection that fails, with a
  report that hides names and addresses.

### Keep your servers

- Folders, tags, saved views and a search over everything.
- Settings set on a folder apply to its servers: account, jump hosts, commands
  on opening, variables and more. A warning colour shows where you are.
- With a Kerberos ticket, finds the servers of a FreeIPA realm that you may open,
  or the computers of an Active Directory domain (tried against Samba only).
- Imports an SSH configuration or a CSV file.
- Exports the servers, rules and snippets you choose, to share or keep them,
  never a password nor a key.

### Work with an AI agent

- Share a pane, or a whole tab, with Claude Code, Codex, Cursor or another MCP
  client: it reads it and proposes commands, which run only when you click.
  [How](docs/reference/agents.md).

### Work

![The command palette over the home page](docs/images/palette.png)

- Tabs and panes, saved as workspaces; type in several panes at once.
- Tells apart keys such as Shift+Enter and Enter for the programs that ask for
  it (first level of the kitty keyboard protocol).
- Run one command on many servers.
- Snippets, command palette, search in the output, themes.
- Shows the pictures that programs send with the iTerm2 sequence.
- Browse, send, fetch and edit files over SFTP.
- Tells you when a long command ends, if you ask.
- Rejoins a `tmux` session, and records a session in a file, if you ask.

### Secrets

- An encrypted vault for passwords, opened with your master password or Touch ID.
- A password can be kept for a whole folder or for one server.
- Offers the kept password to `sudo` and `su`, sent only when you confirm.
- Shows your Kerberos ticket, obtains it, with a one-time code if needed, and
  renews it.
- A Kerberos configuration of its own for a computer that has none suitable.

### Several computers

Synchronizes your servers, snippets and settings, encrypted, through a folder
that another program keeps the same on your computers.

Nothing is sent to the authors of SGKterm: no account, no telemetry. A published
macOS application only asks whether a new version exists, which you can turn off.

## Systems

SGKterm is made first for macOS 26 or later, on Apple silicon. On Linux, it has
packages for 64-bit Intel, AMD and Arm processors, tried in containers on these
releases, not yet on a real desktop:

| Distribution | Release |
|---|---|
| Debian | 13 |
| Ubuntu | 26.04 |
| Ubuntu | 26.10 |
| Fedora | 45 |

A new release of these distributions is added once the packages pass on it, and
removed at the end of its standard support. **On anything else**, older releases
and other distributions included, nothing is promised:
[build SGKterm from its sources](docs/development/building.md).

The pictures show the Linux build, with invented servers.

## Install

### macOS

Download the `.dmg` of the
[latest release](https://github.com/Socle/sgkterm/releases/latest), open it and
drag SGKterm to Applications. Or install it with [Homebrew](https://brew.sh):

```sh
brew tap socle/tap
brew trust --tap socle/tap
brew install --cask sgkterm
```

Either way, it updates itself from then on.

### Debian and Ubuntu

```sh
sudo mkdir -p /etc/apt/keyrings
sudo curl -fsSLo /etc/apt/keyrings/sgkterm.gpg https://packages.sgkterm.com/sgkterm.gpg
sudo curl -fsSLo /etc/apt/sources.list.d/sgkterm.sources https://packages.sgkterm.com/sgkterm.sources
sudo apt update && sudo apt install sgkterm
```

### Fedora

```sh
sudo curl -fsSLo /etc/yum.repos.d/sgkterm.repo https://packages.sgkterm.com/sgkterm.repo
sudo dnf install sgkterm
```

On Linux, updates come with those of your system; SGKterm tells you when a newer
version is served. The packages and their
repository are signed with the key of fingerprint
`8B35 46C5 4978 4323 9362  D63D 106B 710C 5CDB B858`.

## Documentation

- [User guide](docs/user-guide.md): get started.
- [Reference](docs/reference/README.md): the exact behaviour and limits of each feature.
- Contributing: [CONTRIBUTING.md](CONTRIBUTING.md),
  [architecture](docs/development/architecture.md),
  [building and testing](docs/development/building.md),
  [CI, updates and releases](docs/development/releasing.md).
- Reporting a vulnerability: [SECURITY.md](SECURITY.md).

## Licence

[Mozilla Public License 2.0](LICENSE). SGKterm comes with no warranty and no
guaranteed support. The name *SGKterm* and its icon are not covered by the
licence: a modified version distributed to others must use its own.
