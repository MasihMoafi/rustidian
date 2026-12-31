# Releasing Rustidian

A release needs a version bump, one verified commit and a few Actions runs, in this order. Rust builds and tests run on
GitHub, not on this machine. Run network commands directly, without local proxy variables;
`scripts/preflight-release.py` and `scripts/upload-snap.sh` already do.

1. **Version.** Bump `version` in `Cargo.toml` and `Cargo.lock` (the `rustidian` entry), `pkgver` in
   `packaging/aur-bin/PKGBUILD`, the `<release>` in `packaging/rustidian.metainfo.xml` and `version` in
   `npm/package.json` — the npm launcher downloads the release matching its own version, so a stale entry serves
   a stale binary. Rewrite the release notes
   in `scripts/publish-checked-release.py`: they are hard-coded text for one release.
2. **Packaging lint.** The `lint` job in `packages.yml` runs `python3 scripts/lint-packaging.py`. It checks the snap recipe, AppImage layout,
   AppStream and desktop files, workflow pins, licence notices, brand icons, personal paths and that the quick CI check
   runs the same clippy command as the full run.
3. **Quick CI.** Push the branch. `native.yml` (fmt, clippy on every target with `-D warnings`, tests) and
   `packages.yml` (lint, snap, AppImage) must pass.
4. **Full verification.** `gh workflow run ux.yml --ref BRANCH`. It runs clippy, tests and the GUI checks (about 30 min).
5. **Verified package.** `gh workflow run ux.yml --ref BRANCH -f gui_only=true -f package_after_checks=true`.
   Only this run creates the `rustidian-verified-<commit>` artifact that publishing needs. Artifacts live one day.
6. **Preflight.** `gh workflow run ux.yml --ref BRANCH -f preflight_run=RUN_ID_OF_STEP_5`.
   This read-only job checks the branch against the verified package without publishing. Fix any failure before merging.
7. **Publish.** Pin the verified portable archive checksum in the Arch recipe. Merge through a reviewed
   pull request after required checks pass. Confirm the merged tree matches the tested runtime and rerun
   preflight on `main`. Dispatch `gh workflow run ux.yml --ref main -f publish_run=RUN_ID_OF_STEP_5`.
   The publisher requires the selected revision to be the current `main` and leaves the branch untouched.
8. **npm.** Once the release exists and its assets answer, `cd npm && npm publish` (needs a publish-capable
   token in `~/.npmrc`; minting one needs the npm account password). Confirm `npm view rustidian version`
   matches the release. `npm-publish.yml` is ready for trusted publishing (OIDC — no tokens), but it only
   works once a trusted publisher is configured in the package settings on npmjs.com, which npm gates behind
   account 2FA. Until then it fails harmlessly.
9. **Snap.** `scripts/upload-snap.sh PACKAGES_RUN_ID edge`, run `store-smoke.yml`, then
   `snapcraft release rustidian REVISION stable`.
10. **AUR.** Put the tarball's SHA-256 from the release into `packaging/aur-bin/PKGBUILD`, then push to the AUR.

Known traps, each one a failure we had: the full run does not create the verified artifact (step 5); a branch cut from the
old public `main` fails clippy until the egui rename fixes are in; the app once wrote `.rustidian/agent-context.md` into every
opened folder and failed two GUI checks; the snapcraft `rust` plugin cannot find `rustup`, so the recipe installs Rust itself;
appimagetool validates the AppStream file strictly.
