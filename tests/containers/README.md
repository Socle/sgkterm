# Test servers

A disposable Kerberos realm, `SGKTERM.TEST`, with OpenSSH servers. Tests never
use a real realm.

```mermaid
flowchart LR
  client -->|SSH| bastion -->|SSH| inner
  client -.->|Kerberos| kdc
```

| Name | Role | From this machine |
|---|---|---|
| `kdc.sgkterm.test` | MIT KDC | `127.0.0.1:18088`, TCP and UDP |
| `bastion.sgkterm.test` | OpenSSH, trusted for delegation | `127.0.0.1:18022` |
| `inner.sgkterm.test` | OpenSSH, reachable only through the bastion | Not published |
| `el9.sgkterm.test` | OpenSSH 9.9, on Enterprise Linux 9 | `127.0.0.1:18023` |
| `el8.sgkterm.test` | OpenSSH 8, on Enterprise Linux 8 | `127.0.0.1:18025` |
| `password.sgkterm.test` | OpenSSH accepting passwords only, one session per connection | `127.0.0.1:18024` |
| `ldap.sgkterm.test` | OpenLDAP holding entries shaped as FreeIPA's | `127.0.0.1:18390` |

The servers other than `password` also serve files over SFTP.

`KDC_PORT`, `BASTION_PORT`, `EL9_PORT`, `EL8_PORT` and `PASSWORD_PORT` change the
published ports.

Start the servers and write `krb5.conf`, `known_hosts`, the passwords, two user
keys and three ticket caches (`alice.ccache`, `bob.ccache` and the already expired
`expired.ccache`) and the authorities of the KDC (`ca.pem`, and `intermediate.pem` between it and the KDC) into `.state/`:

```bash
tests/containers/up.sh
```

Stop them and remove everything:

```bash
tests/containers/down.sh
```

Start, check and remove, as the CI does (`KEEP=1` leaves them running). The
checks include the sessions of `sgkterm-core`, so `cargo` must be on `PATH`:

```bash
tests/containers/test.sh
```

## Active Directory

A domain, `AD.SGKTERM.TEST`, served by Samba, with a server joined to it, proves
the discovery of an Active Directory. It is not part of the checks nor of the CI:
run it when what reads such a directory changes. Its image downloads about 40 MB
of Debian packages the first time, and its controller runs as root in its
container. LDAP is on `127.0.0.1:18391`, Kerberos on `18089`, the joined
server on `18027` (`AD_LDAP_PORT`, `AD_KDC_PORT`, `MEMBER_PORT`).

```bash
tests/containers/samba-test.sh
```

It has more than a thousand computers, past what a domain gives at once, one
disabled, one running Windows, one not joined yet, and two groups. It is what a
new version of `ldap3` is tried against before the corrected copy is left. Samba is not Active Directory: signing and channel binding policies, forests and
trusts are not proven here.

## Trying the application

With the servers started, in the connection dialog of SGKterm (Command-N):

| Case | Server | Jump hosts | Key file or secret |
|---|---|---|---|
| Key file | `alice@127.0.0.1:18022` | | `tests/containers/.state/id_ed25519` |
| Protected key | `alice@127.0.0.1:18022` | | `.state/id_rsa`, `KEY_PASSPHRASE` of `.state/env` |
| Agent | `alice@127.0.0.1:18023` | | `ssh-add tests/containers/.state/id_ed25519` first |
| Password | `alice@127.0.0.1:18024` | | `SSH_PASSWORD` of `.state/env` |
| Jump host | `alice@inner.sgkterm.test:2222` | `alice@127.0.0.1:18022` | `.state/id_ed25519` |

With a Kerberos ticket, nothing is asked. Start SGKterm with the configuration of
the test realm and the ticket `up.sh` obtained, from the repository root, then
connect to `alice@localhost:18022`, or to `alice@inner.sgkterm.test:2222` through
it:

```bash
KRB5_CONFIG="$PWD/tests/containers/.state/krb5.conf" KRB5CCNAME="FILE:$PWD/tests/containers/.state/alice.ccache" cargo run --package sgkterm-app
```

The realm knows the servers by their names: through `127.0.0.1`, Kerberos fails and
the other methods follow. Give the key file as an absolute path, or one starting with `~/`. The keys SGKterm
records for these servers become wrong once they are removed: delete their lines
from its `known_hosts` before trying a new set.

## Principals

`alice` and `bob`, with passwords drawn at the first start (`.state/env`). Both may
hold forwardable tickets, renewable for 7 days. Only `alice` has an account on the
servers.

## Directory

An OpenLDAP server, on port 18390 (`LDAP_PORT`), holds entries shaped as those of
FreeIPA: `alice` may open `localhost` and `inner.sgkterm.test`, whose keys it
records, but not the two database hosts. It opens to a ticket of the realm and
gives `bob` two entries at most, as a directory cutting its answers short would.
Its object classes are stand-ins: the behaviour of FreeIPA itself is checked in
[freeipa/](freeipa/README.md).

## SSH keys and password

Every server but `password` accepts `.state/id_ed25519` and `.state/id_rsa`, the
latter protected by `KEY_PASSPHRASE`. `password` asks for `SSH_PASSWORD`, by the
`password` and `keyboard-interactive` methods.

## Limits

- One unprivileged user runs everything, so the servers only let `alice` in, and
  there is no PAM. Checking a password needs root: the `password` server alone
  runs as root in its container.
- Three OpenSSH versions: the one of Debian trixie, and those of Enterprise Linux
  9 and 8.
- The directory is not FreeIPA: how it computes memberships, hides entries and
  limits searches is not that of [FreeIPA](freeipa/README.md).
