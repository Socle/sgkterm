# CI, updates and releases

## CI and merging

Every pull request runs the checks on Linux and macOS. The FreeIPA check installs
its server only for a change of how SGKterm talks to it
(`scripts/freeipa-needed.sh`) and succeeds at once otherwise. Both can also be started by
hand, from the Actions tab or with `gh workflow run`. The main branch only takes
a pull request whose checks passed.

Renovate is the only dependency manager; Dependabot stays disabled.

release-please opens the release pull request; choose *Approve workflows to run*
on it to start its checks. Releases stay drafts, and nothing is signed nor
published by the CI.

## Updates

The engine is [Sparkle](https://sparkle-project.org), fetched by
`scripts/fetch-sparkle.sh` and checked against its fingerprint. It accepts a version only from a
signed feed naming a signed archive. The maintainer creates the key pair once, on
their Mac; the private key stays in their keychain, with a copy kept offline, and
the command prints the public key:

```bash
scripts/fetch-sparkle.sh && .sparkle/release/bin/generate_keys --account sgkterm
```

Without that key and the signing certificate, installed applications accept no
further version.

To try updates, a build for trying is given the key and the address of a feed
served on the computer:

```bash
SGKTERM_UPDATE_KEY='<public key>' SGKTERM_UPDATE_FEED=http://127.0.0.1:8123/appcast.xml SGKTERM_VERSION=0.1.0 scripts/package-macos.sh
```

Without them, `cargo run` and a build for trying have no update engine and no
update menu.

## Releasing

Publishing takes, on the maintainer's Mac only and kept in their keychain:

- a *Developer ID Application* certificate of their Apple Developer account;
- the update key above;
- the credentials the notary service asks for, saved once under a name. The
  command asks for an app-specific password of the Apple account:

```bash
xcrun notarytool store-credentials ssh-app-notary --apple-id '<Apple account>' --team-id '<team>'
```

The certificate with its private key, and the update key (`generate_keys
--account sgkterm -x <file>`), are copied somewhere offline before the first
release.

From a checkout of the version's tag, with nothing uncommitted:

```bash
SGKTERM_SIGN_IDENTITY='Developer ID Application: <name> (<team>)' SGKTERM_UPDATE_KEY='<public key>' scripts/release.sh <version>
```

It assembles the application with the hardened runtime and no entitlement
(`scripts/check-signature.sh`), **sends it and its disk image to Apple** to be
notarised, staples both, has Gatekeeper judge them and writes the signed update
feed, all in `target/dist/<version>`. It publishes nothing.

## Linux releases supported

[`packaging/linux/releases.txt`](../../packaging/linux/releases.txt) is the only
list: the packages are tried on each of its releases, and the table of the README
must agree. One program is built for all, on Debian stable.

Every week, the *Linux releases* workflow compares the list with
[endoflife.date](https://endoflife.date) and opens an issue when a release comes
out or reaches the end of its standard support. It also installs the latest
published packages on Debian testing and Fedora Rawhide, to learn early of what
would break; that trial blocks nothing.

The repository also holds `latest`, the highest version it serves: the
application reads it to tell that a newer one is there.

The package repository keeps the latest patch of each of the ten newest minor
versions (`scripts/linux-releases.sh keep`, given the version tags).

Its root page (`scripts/linux-releases.sh page`) says how to install, on what, and
which key signs.
