# Connecting

## Quick connection

⌘N (Ctrl+Shift+N) asks for:

- a server, written `account@address:port`;
- optionally, the servers to go through first (jump hosts), separated by commas;
- optionally, a private key file, typed or picked with *Choose…*.

### Order of the sign-in methods

1. Your Kerberos ticket, shown first.
2. The key file you named, the keys of the SSH agent, the usual files of `~/.ssh`.
3. A password.

A server of the inventory may be opened with an [identity](servers.md#identities),
which sets the account and this order.

### Suggestions while you type

Choose with the arrows, then Return. In this order:

- the last 20 destinations that reached a shell, latest first, with their jump
  hosts and key file;
- the servers named in `~/.ssh/config`;
- the servers of the [inventory](servers.md).

Not suggested, though they work when typed: names made for Git (logging in as
`git`, or leading to a forge such as `github.com`). Not suggested either: names
SGKterm cannot open, such as those reached through a `ProxyCommand`.

Recent destinations are kept in clear in `recent.toml`, in the
[folder of SGKterm](settings.md). The cross beside one forgets it; deleting the
file forgets them all.

## SSH configuration

SGKterm reads `~/.ssh/config` and never writes it.

**Applied:** `Host`, `Include`, `HostName`, `User`, `Port`, `IdentityFile`,
`IdentitiesOnly`, `IdentityAgent`, `ProxyJump`, `UserKnownHostsFile`,
`GlobalKnownHostsFile`, `HostKeyAlias`, `ConnectTimeout`, `ServerAliveInterval`,
`ServerAliveCountMax`, `PreferredAuthentications`, `PubkeyAuthentication`,
`PasswordAuthentication`, `GSSAPIAuthentication`, `GSSAPIDelegateCredentials` and
`ForwardAgent` (`yes` or `no`; a socket or a variable is ignored).

**Not applied:**

- A server reached through a `ProxyCommand` is refused.
- Other options, and whole `Match` blocks, are ignored and named in the terminal.
- A session opens no forwarding. Those the file writes are offered as
  [tunnels](tools.md#tunnels).

## Host keys

- SGKterm reads the known hosts files of OpenSSH.
- Keys you accept are recorded in its own `known_hosts` file. It never writes to
  `~/.ssh`.
- When a server presents another key than the recorded one, the window shows
  both fingerprints and where the former is recorded. Nothing is sent meanwhile,
  and Return alone refuses. *Replace the key* records the new one and sets the
  former aside in the file of SGKterm; the files of `~/.ssh` are not changed, so
  `ssh` keeps refusing until you update them. A revoked key, or one the directory
  does not publish, cannot be replaced. A diagnosis only reports.

## Kerberos

SGKterm uses the ticket of the computer, however it was obtained. It asks for the
server `host/<name>`, the name being the one connected to.

When Kerberos does not open an account, the terminal says why and the other
methods follow. Holding no ticket is mentioned only if nothing else works.

### Delegation

The ticket is delegated to a server only if:

- the SSH configuration or the [inventory](servers.md#settings-of-a-folder-or-a-server)
  asks for it; or
- you set `ticket_delegation`, for the servers the realm marks as safe.

A jump host never receives it unasked.

### The ticket window

The ticket button, or ⇧⌘K (Ctrl+Shift+K), shows where you stand. It obtains a
ticket with your password and, if the account needs one, a one-time code.

- For a one-time code, a computer not configured with the authority of the realm
  needs `kerberos_ca_file`.
- *Renew this ticket* renews it from half of its life, so that it has time left
  when the computer goes to sleep, and tells you when it ends. A ticket that
  reaches its end during a sleep can no longer be renewed.
- With the password kept in the vault, and no code, the next ticket is obtained
  by itself once the vault is open.
- A refused sign-in is never retried by itself, so that the account is not locked.
- *Get ticket* always asks for a ticket. With the password kept in the vault, leave the
  field empty: the field says it is saved, and *Erase* removes it. *Save* keeps what you chose for
  the ticket without asking for one.

## The SSH agent

The keys of the agent come second in the [order above](#order-of-the-sign-in-methods).
Which agent is asked, from the strongest word:

1. the *SSH agent* of the server, then of its folders (*Access* tab): the path of
   a socket, written absolutely or under `~/`, or `none` for no agent;
2. `IdentityAgent` of `~/.ssh/config`;
3. `ssh_agent` of the [settings](settings.md);
4. `SSH_AUTH_SOCK`.

An application opened from the Dock or the Finder does not have the agent of your
terminal: an agent of a password manager (its socket is in `~/.ssh` or in a
folder of the application) is chosen here, once for a folder or in the settings
for all servers.

The socket cannot be picked in a file window, which does not list it: type the
path, or paste it (in the Finder, select the file and press ⌥⌘C).

*Diagnose Connection…* says which agent was asked and how many keys it holds, or
that it did not answer, in which case the key files are tried.

## Agent forwarding

A server is lent your SSH agent only if the
[inventory](servers.md#settings-of-a-folder-or-a-server) or the SSH configuration
says so. Nothing does by default. The agent lent is the one described
[above](#the-ssh-agent).

- The programs of that server, its administrators included, can then **use** the
  keys of the agent, though not read them, for as long as the session lasts.
- The terminal says so as it opens.
- Only the destination of a session is lent it: never a jump host, never a
  [tunnel](tools.md#tunnels).

## Diagnosing a connection

*Diagnose Connection…* is in the *Tools* menu, the right click of a server
terminal (a failed connection recalls it), the inventory (*Diagnose*, with one
server chosen) and the quick connection.

It follows the opening of the connection step by step, with the time each answer
took:

- the ticket held;
- for a server of the inventory, where each setting comes from;
- the account and methods of each server of the route;
- the addresses found and the time to reach them;
- the key of the server and why it is trusted;
- the methods offered, the keys presented, what became of each, and why Kerberos
  was not used.

It stops once the account is open: no shell, no forwarding. Questions are asked
as for a session, and a key you accept is recorded. Nothing is taken from the
vault.

**Sharing the report.** *Copy report* hides the names of servers and accounts,
the realm, the folders of the inventory, the addresses, the key fingerprints, the
paths of key files and your home folder. Read it before you send it: a message of
a server can name things in ways that are not recognised. *Copy complete report*
hides nothing. Neither is sent anywhere or written to disk.

## Machine summary

*Machine summary* (right click on a terminal, *Tools* menu, palette) reads what
the server is: system and version, time up, load, memory and the disk of `/`. A
line above the terminal shows it until closed. A server or a folder can ask for it
on connecting; nothing does unless set.

- It is read once, by a fixed command that only reads, on a channel of its own.
  Nothing is typed in the terminal or enters the shell history.
- **The server may log that command.** On an account with a forced command, asking
  runs that command once more.
- Linux servers only. Elsewhere, or if the server refuses the channel, nothing
  shows unless you asked, and the session goes on.
