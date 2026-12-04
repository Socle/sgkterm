# Contributing

SGKterm is under the [Mozilla Public License 2.0](LICENSE). What you contribute
is distributed under it. Report vulnerabilities as [SECURITY.md](SECURITY.md)
says, not in an issue.

## Building and checking

Start with:

- [Architecture](docs/development/architecture.md): where things are.
- [Building and testing](docs/development/building.md): what each system needs.
- [CI, updates and releases](docs/development/releasing.md).

 Every check that must pass
runs in the Linux toolchain:

```sh
scripts/in-docker.sh scripts/check.sh
```

```sh
scripts/scan.sh
```

## Changes

- Discuss first a change of visible behaviour, a new dependency, or anything
  touching cryptography.
- Write the test first. The logic belongs in `sgkterm-core`, which knows nothing
  of the interface and is where it is tested.
- Every text shown exists in English, French and Spanish.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/):
  releases and the changelog are made from them.
- Dependencies are updated by Renovate only.
- Tests, examples and reports use invented names (`alice`, `*.sgkterm.test`,
  `EXAMPLE.TEST`), never those of real machines, accounts or realms.
