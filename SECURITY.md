# Security policy

Rustidian is a local-first desktop application. Vault files, OpenRouter
keys and local profiles are sensitive even though the project itself is
open source.

## Supported versions

Only the latest published release receives security fixes. Build and
test fixes on current `main` before asking users to upgrade.

## Reporting a vulnerability

Do not open a public issue with vulnerability details, proof-of-concept
input, private note content, keys or personal paths.

Use GitHub's private vulnerability report flow when it is available:
<https://github.com/MasihMoafi/rustidian/security/advisories/new>.

If that flow is unavailable, open a minimal public issue saying only
that you have a security report, without details. The maintainer can
then arrange a private channel.

Please include, once in a private channel:

- the affected release or commit and operating system;
- the security impact and reproduction steps;
- whether data exposure, code execution, credential handling or an
  update/package mechanism is involved;
- a synthetic Markdown fixture rather than private notes.

## Update and dependency policy

Dependency updates are grouped and reviewed through automation plus CI.
Security updates are handled ahead of routine feature work when a fix
is available. Rustidian does not auto-update itself; users install a
verified package or release archive.
