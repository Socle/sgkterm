# Architecture

All the logic lives in `sgkterm-core`, which knows nothing of the interface:
`scripts/check-core-deps.sh` enforces it, and it is where behaviour is tested.
`sgkterm-app` draws what the core says with GPUI and hands it what the user does.
The crates that call the system or a C library are kept apart and small, so that
`unsafe` code stays in them.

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
