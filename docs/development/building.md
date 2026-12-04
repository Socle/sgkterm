# Building and testing

## Working on the code

Write the test first. The core must keep at least 80 % line coverage.

What costs time in the core is measured, without thresholds, by:

```bash
cargo run --release --package sgkterm-core --example measure
```

macOS needs `rustup` and Xcode with its Metal toolchain; the Rust version comes
from `rust-toolchain.toml`. Linux needs the packages of
[tools/linux-packages.txt](../../tools/linux-packages.txt).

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
its own (see [Settings](../reference/settings.md#where-files-are)), so it never touches those of the SGKterm in
use. At its first start it offers to copy the files of SGKterm, and its menu does
so later; what it held is then kept in a folder beside. To use SGKterm every day,
assemble the application its users get, then move `target/release/SGKterm.app` to
`/Applications`. A published application updates itself and must open on any Mac,
so it is assembled with the public key that verifies its updates (see
[Updates](../reference/security.md#updates)) and a Developer ID certificate (see
[Releasing](releasing.md#releasing)):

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
[tests/containers](../../tests/containers/README.md), never a real realm.

### Linux packages

Build the program in release mode in the toolchain container (it lands in the
volume `/target`; copy it to `target/linux-release/sgkterm`), then package it.
Packages to publish are compiled with `SGKTERM_PUBLISH=1`, as the packaging
workflow does: without it the program is a build made to be tried.


```bash
scripts/package-linux.sh build   # a .deb and an .rpm in target/dist-linux/<version>
scripts/package-linux.sh check   # installs, updates and removes them on each supported release
```

`repo` signs apt and rpm repositories with the key named in `SGKTERM_REPO_KEY`,
read from the keyring folder `GNUPGHOME`.
