# ldap3 0.12.1, with two corrections

The crate as published on crates.io (commit
`1107b192bb12783d8727025a77aeec079612afad` of
<https://github.com/inejge/ldap3>), under its licences, changed by SGKterm.

## Why

With a sealed GSSAPI connection, the published crate reads one message of a SASL
buffer and drops the others when the next buffer has already arrived. A directory
that gathers several messages in a buffer, as an Active Directory does, then
leaves a long search waiting, or could have it end with entries missing. The same
correction is proposed upstream:
<https://github.com/inejge/ldap3/pull/160>.

The second one: in `gssapi_bind`, the published crate checks that the server
offers the layer it needs with `|` where `&` is meant, so the check never fails.
An offer that is too short stops the bind with an error instead of a panic. No
algorithm changes. When leaving this copy, look at that line again.

## What changed

- `src/protocol.rs`: what is unwrapped is kept apart from what is received, in
  `decode_sealed`, which reads every message of a buffer, awaits the rest of a
  message or of a length, and is tested.
- `src/conn.rs`: the field holding it.
- `src/ldap.rs`: `offers_layer`, tested.
- `Cargo.toml`: the examples and development dependencies are left out; the
  default features are those SGKterm uses, so that `cargo test -p ldap3` runs the
  tests.
- `src/exop_impl.rs`, `src/ldap.rs`: two warnings of the compiler, silenced by
  building `StartTLS` with TLS alone and by naming `i32::MAX` as it is now.

## Leaving it

`scripts/check-vendored.sh` fails once the application no longer uses this copy,
which an update of `ldap3` does. Then try the new version with
`tests/containers/samba-test.sh`: when it passes, remove this folder, the patch in
the root `Cargo.toml`, the check and its line in `scripts/check.sh`
([ADR 0013](../../docs/adr/0013-ldap3-corrige.md)).
