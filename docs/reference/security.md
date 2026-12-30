# Security and privacy

To report a vulnerability, see [SECURITY.md](../../SECURITY.md).

## Vault

The *Security* menu opens it, locks it, changes its master password, starts it
over and lists the keys of `~/.ssh`. Its file is `vault.toml`, next to
`settings.toml`.

**Keeping secrets**

- When a connection asks for a password or passphrase, the dialog offers to
  remember it. If the vault is not open, accepting unlocks it (or creates it)
  first; giving up there returns to the question. *Unlock the vault* alone uses
  the secret it already holds.
- When a connection asks for a secret and the vault is closed, unlocking it is
  proposed at once; on a Mac where Touch ID opens it, the finger is asked for
  directly. Cancelling Touch ID leaves the master password; cancelling that
  leaves the question, where the secret can be typed. A tab not shown proposes it
  when you go to it. It is proposed once, and not after a refused password.
- One unlocking serves everyone: panes and tunnels waiting for a secret take it
  from the vault, however it was opened, unless something was already typed in
  their question. The same account then waits for its password to prove right
  before it is sent to another server. Giving the proposal up gives it up for
  every connection already started.
- A secret is kept only once it has proved right.
- A kept password answers only a prompt asking for the account password, never a
  one-time code.
- The list of the vault also adds, edits and forgets passwords. *Add a sudo
  password…* keeps the `sudo` password of an account name, which is never used to
  log in. It is kept for an account name, with a scope saying where it is offered:
  **every server**, **chosen tags and servers** (a tag, or `@` and a server name;
  only those that exist), or **nowhere** (kept, not offered). A scope with tags and
  servers adds them up: a server is reached if it carries a tag or is one of them,
  whether the tag is its own, its folder's, a rule's or a group of the directory.
  A password with no scope, like those kept before scopes existed, is offered where
  passwords are filled, as before.
- The password of a login is not added by hand: keep it with an identity, a folder
  or a server. It answers `sudo` too, so a password for `sudo` is only needed when
  it differs. At a `sudo` prompt, the first that is kept wins: the account's own
  password, then those of the server, its folders and the identity, then the one for
  `sudo`.
- *Add an identity…* opens the window of an identity, for a folder or a server.
  *Edit…* on a line of an identity, a folder or a server opens its window, password
  included, then returns to the vault; on a password for `sudo` it edits the scope and,
  if you type one, the password.
- When the tags and servers of a scope no longer exist (a tag removed, a server
  deleted), SGKterm asks whether to **disable `sudo`** for that password (kept, offered
  nowhere), **delete the password**, or decide **later**.
- The scope is not a secret: it is written in `organisation.toml`, in clear, beside
  the other accounts noted outside the vault, never in `vault.toml`. It is not part of
  an export.

**Passwords of a folder or a server.** The *Access* tab of their window keeps a
password in the vault, for the account named on the same tab. It answers the password prompt of
the destination when the vault is open, that account has no password of its own
there, and the server, or one of its folders (nearest first), has one for that
account. It is sent without asking: moving a server into a folder, by hand or by
a classification rule, gives it that folder's password. Jump hosts and proxies
never receive it. At a `sudo` prompt it is offered, never sent without your
validation, when the account on that server has no password of its own. The
window erases it on saving; the vault list erases it at once.

So that these windows can say whether a password is kept while the vault is
closed, `vault.places.toml`, beside the vault, lists **in clear** the folders,
servers and account names that have one, never a password. It is rewritten when
the vault is opened or changed, and is not synchronized: after a vault is
received, the window says nothing until it is opened.

**Locking.** It never opens without your master password or your finger. It locks before the computer sleeps and,
by default, after 15 minutes without activity; that time is a
[setting](settings.md) and can be turned off, in which case it stays open until
you lock it, quit, or the computer sleeps. While a secret is typed in a dialog, macOS
secure input keeps other programs from reading the keyboard.

**Master password**

- Change it from the vault list or the *Security* menu; the current one is asked.
  This also changes the vault key and turns Touch ID off, so that an older copy of
  the file opens nothing added afterwards. That copy still opens with the old
  password.
- **A forgotten password cannot be recovered.** "Forgotten password?" or "Start
  the vault over" warns, then creates an empty vault. The former file is kept as
  `vault.previous.toml`, still sealed by its password (only the latest). To go
  back, quit SGKterm and rename it `vault.toml`.

**Touch ID** (Mac)

- Off by default; the master password always works.
- Wherever the vault is to be opened, the finger is asked for at once; cancel it
  to type the master password.
- After adding or removing a fingerprint, disable and enable it again.
- Disabling it asks for the master password and changes the vault key.

> The Secure Enclave key is not tied to the application: another program of your
> session that reads the vault file can show a Touch ID request of its own, and
> answering it gives that program the vault. Only confirm requests you started.

## SSH keys

The key list copies a public key, or creates an Ed25519 key. It never replaces a
file.

## AI agents

Off until allowed. An agent reads only the panes shared with it and acts only
through a proposal you click, unless you let commands run by themselves on panes
for a while; what destroys or raises rights then still takes a click, by a list
that is not complete. It reaches SGKterm by a local socket, without any
network port. See [AI agents](agents.md).

## Log

A small local log, in `~/Library/Logs/SGKterm` (macOS) or
`~/.local/state/sgkterm` (Linux), under 512 KB; *Tools ▸ Show Logs* shows it.

- **Written:** start and quit, kind of each connection or directory failure, files
  that could not be read, where it stopped on a fault.
- **Never written:** names of servers or accounts, secrets, anything typed or from
  a terminal.
- **Never sent.**

## Updates

The published macOS application looks for a new version at each start, twice a day,
and through *Check for Updates…*; the item below turns the search off.

- Only the update feed is requested; nothing about the computer is sent.
- A version is proposed, never installed by itself.
- If restarting would cut a server session, a tunnel or a local terminal you typed
  in, it waits until you quit. Once you chose to install, quitting installs.

On Linux, updates come from the package manager. SGKterm asks it, twice a day, what
version it offers (`apt-cache policy sgkterm`, or `dnf` from its cache), and shows a
notification the first time a newer one is there, with the command to run. It
fetches nothing and sends nothing itself; a build made to be tried does not ask.
