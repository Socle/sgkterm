# FreeIPA test server

A disposable FreeIPA realm, `IPA.SGKTERM.TEST`, separate from the plain Kerberos
one: it is far heavier. Tests never use a real realm.

| What | Value |
|---|---|
| KDC | `127.0.0.1:18188`, TCP and UDP |
| LDAP | `127.0.0.1:18389` |
| Users | `admin`; `carol`, member of `webadmins`; `dave`; `omar`, with a one-time code |
| Hosts, each with an SSH public key | `web1` (host group `web`), `db1` |
| HBAC | `allow_all` disabled; `webadmins_ssh` lets `webadmins` use `sshd` on `web` |

`IPA_KDC_PORT` and `IPA_LDAP_PORT` change the published ports. Passwords are drawn
at the first start (`.state/env`).

Start, installing and filling the server the first time (about 3 minutes and 1 GB
of memory on an M2 Pro):

```bash
tests/containers/freeipa/up.sh
```

Stop it and remove its data:

```bash
tests/containers/freeipa/down.sh
```

Install, check and remove (`KEEP=1` leaves it running); the checks include the
tests of `sgkterm-core` against this server, so `cargo` must be on `PATH`:

```bash
tests/containers/freeipa/test.sh
```

If filling the directory fails halfway, run `down.sh` before starting again.

The container needs no privilege, only a writable cgroup (`writable-cgroups`,
Docker 28 or later).

## Rights

The tests of the core take rights away from `carol`, one at a time, to check that a
discovery says what it could not read:

```bash
tests/containers/freeipa/compose.sh exec -T ipa /scripts/rights.sh rules-hidden
```

`restore` gives everything back.

## One-time passwords

`omar` types a password immediately followed by the current code, over a channel
armoured by an anonymous ticket (`kinit -n`, then `kinit -T`). The code of the
moment:

```bash
tests/containers/freeipa/compose.sh exec -T ipa /scripts/totp.py
```

SGKterm does the same from its ticket dialog, with the code in its own field.

## web1

`web1.ipa.sgkterm.test` is also a real OpenSSH server, on port 18222
(`IPA_WEB1_PORT`), letting `carol` in with a Kerberos ticket. `up.sh` gives it its
keytab and records its host key in the directory. The tests reach it by its name:
`/etc/hosts` must point it to `127.0.0.1`.

## Not there yet

No host runs behind the other names: their entries only exist in the directory.
