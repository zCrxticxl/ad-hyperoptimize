# Releasing AD HyperOptimize

`main` is protected: pull requests must pass the quality checks (`frontend`, `backend`) and the security checks (`gitleaks`, `dependency-review`, `cargo-audit`, `npm-audit`) before merge.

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

### Exception for installers without Authenticode

1. After the protected checks pass, only zCrxticxl can run [Package installers without Authenticode](../.github/workflows/package.yml) from `main`. Enter `X.Y.Z` without a leading v and the full 40-character commit SHA. The commit must be reachable from `origin/main`, all three manifests and both lockfiles must agree, and `vX.Y.Z` must be unused.
2. Download `vX.Y.Z-windows-x64` within seven days. It contains the app EXE, NSIS setup, its Tauri `.sig` and the MSI. Ignore the intermediate `unsigned-windows-x64` artifact. A separate signing runner checks the EXE version, updater signature and hashes. The workflow creates no tag or release and skips the regular Authenticode and Defender gates.
3. Before publishing, verify the downloaded setup again using [the verifier](RELEASE_SIGNING.md#exception-verification). Prepare `SHA256SUMS.txt` for both installers using their final download names. In `latest.json`, set the version, notes, UTC publication date and `platforms.windows-x86_64` entry with the final tagged setup URL and the trimmed contents of the .sig file.
4. As the owner, stage a GitHub draft for the exact reviewed SHA and new tag. Upload the two installers, checksum file and manifest. Check uploaded digests and manifest values before publishing. Disclose the missing Windows signatures and list only tests actually run. Recheck the public downloads. Never replace published assets.

## 5. If something is wrong

If verification fails, inspect the evidence and any unpublished draft before retrying. Follow the [draft retry procedure](RELEASE_SIGNING.md#defender-gate-and-evidence). Do not rush out a same-day follow-up. If a published build needs a fix, use a new version and tag rather than replacing files that users may already have downloaded.
