# Releasing AD HyperOptimize

This guide covers the regular release workflow. `main` is protected: pull requests must pass the `frontend` and `backend` checks before merge.

## 1. Collect

- Merge feature work into `main` via pull requests. Every change that users notice gets a line in `CHANGELOG.md` under `## Unreleased`.
- Batch fixes. A typo or a single small fix does not need its own release; let it ride with the next one.

## 2. Verify before tagging

Run `npm ci`, then the [quality checks in the README](../README.md#build-from-source). These include the frontend build and tests, release-script tests and Rust checks.

Run the read-only system tests on a real Windows machine:

```
cargo test --manifest-path src-tauri/Cargo.toml --locked -- --ignored read_only_scans real_health_scan --nocapture
```

Then do a manual pass on a **disposable Windows VM**, never the release machine:
- Windows 10 22H2 and Windows 11 (current release).
- English and German.
- Run as admin and as a standard user.

On each VM:
- Open System Health Check, then *Optimize My PC*: apply, read the result categories, undo from the history, rescan.
- *Reset all* for retired tweaks.
- Open each sidebar section once; no page may show an error banner on a healthy system.

Write down what was tested, and on which build, in the PR or release notes.

## 3. Version and changelog

- Bump the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`. Keep the root package versions in `package-lock.json` and the app entry in `src-tauri/Cargo.lock` in sync.
- Rename `## Unreleased` to `## vX.Y.Z - Short title`. The in-app changelog and the regular workflow's GitHub release notes use that section.

## 4. Tag and publish

- Run the regular `Release` workflow on `main` with `publish=false` to build, sign and scan without publishing. This requires the configured signing credentials and dedicated Windows runner. See [Windows release verification](RELEASE_SIGNING.md) for setup and evidence.
- After reviewing the evidence and approving publication, run with `publish=true`. The workflow creates the version tag after verification and checks the uploaded assets before publishing the draft. Pushing a matching `v*` tag also triggers publication with the same checks.
- Check the release page:
  - installers present
  - `SHA256SUMS.txt` matches
  - `latest.json` identifies the new version and points to its NSIS installer
  - the updater key fingerprint matches the one documented in the README

The [v1.8.0 release](https://github.com/zCrxticxl/ad-hyperoptimize/releases/tag/v1.8.0) used a one-time packaging workflow without Windows signing or a Windows 10/11 VM installation test. Its in-app update was signed. This exception does not change the regular workflow.

## 5. If something is wrong

If verification fails, inspect the evidence and any unpublished draft before retrying. Follow the [draft retry procedure](RELEASE_SIGNING.md#defender-gate-and-evidence). Do not rush out a same-day follow-up. If a published build needs a fix, use a new version and tag rather than replacing files that users may already have downloaded.
