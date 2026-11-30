# Rustidian agent rules

Rustidian is a native Rust desktop notebook for ordinary Markdown
folders, with Obsidian-like workflows and faster everyday use.

## Thesis

Obsidian's familiar workflows without its weight: portable vaults,
native speed, safe editing and behavior verified on the real UI.

## Non-goals

- A proprietary vault format or a hosted service.
- Obsidian plugin compatibility claims without a working runtime.
- Platform support beyond Linux unless a change is verified there.

## Start here

- User promises and install paths: `README.md`.
- Coverage and known gaps: `docs/PARITY.md`.
- Contribution and verification workflow: `CONTRIBUTING.md` and
  `docs/VERIFYING.md`.
- Release process: `docs/RELEASING.md`.
- If `.agents/AGENTS.local.md` exists, read it before acting. It is
  maintainer-local, untracked and must never be committed.

## Rules

- Start branches from `origin/main` unless the task names another base.
- This repository is public. Never commit personal notes, profiles,
  credentials, session logs, private paths or machine-specific state.
- Use `demo-vault/` or a disposable copy for checks. Never open or
  modify a user's real vault or profile.
- Preserve ordinary Markdown bytes, atomic saving, external-change
  detection and chronological Undo/Redo.
- Run cheap checks first: formatting and lint locally; compile, test
  and GUI verification on GitHub Actions unless maintainer-local
  instructions say otherwise.
- A behavior claim needs real input against the real window, the exact
  binary hash and the named harness section or artifact. Do not claim
  parity or speed from a narrow test.
- Reuse existing vault, rendering and input paths. Keep generated
  artifacts out of Git unless packaging requires them and their
  regeneration is documented.
- Do not commit `target/`, `reports/`, local profiles or secrets.
