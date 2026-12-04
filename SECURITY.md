# Security

SGKterm opens connections to servers, keeps secrets in a vault and handles
Kerberos tickets: reports of vulnerabilities are welcome.

## Reporting a vulnerability

Please do not open a public issue. Use **Report a vulnerability**, in the
*Security* tab of the repository, which opens a private advisory.

Say which version and system, what an attacker needs, what they get, and how to
reproduce it. Use invented names and test realms: never send a password, a key, a
ticket cache, a vault or the names of real machines.

## What is covered

The latest released version. Dependencies are followed by Renovate and checked
at each change (`cargo deny`, Trivy); a flaw in one of them that SGKterm exposes
is worth reporting too.
