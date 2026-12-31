<div align="center">

<img src="assets/banner.svg" alt="AD HyperOptimize" width="100%"/>

# ⚡ AD HyperOptimize

**Check your Windows gaming setup, change only what makes sense for your PC, and undo supported changes.**

[**Download for Windows 10/11 (x64)**](https://github.com/zCrxticxl/ad-hyperoptimize/releases/latest) · [What's new](CHANGELOG.md) · [Discord](https://discord.gg/vFaKsVuxKP)

**Before installing** — You need administrator rights. The installers have no Windows Authenticode signature. [Check the SHA-256 hash](CODE_SIGNING.md#verify-a-downloaded-installer) before running one. Some cleanup actions delete files permanently.

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows11&logoColor=white)
[![Latest release](https://img.shields.io/github/v/release/zCrxticxl/ad-hyperoptimize?style=flat-square&color=4ade80)](https://github.com/zCrxticxl/ad-hyperoptimize/releases/latest)
[![Stars](https://img.shields.io/github/stars/zCrxticxl/ad-hyperoptimize?style=flat-square&logo=github&color=7c5cff)](https://github.com/zCrxticxl/ad-hyperoptimize)
[![License: source-available, non-commercial](https://img.shields.io/badge/license-source--available%2C%20non--commercial-38bdf8?style=flat-square)](#license)

<img src="assets/screenshot-health-check.png" alt="System Health Check: system overview, optimization status, gaming setup checks and recommendations" width="90%"/>

<sub>System Health Check: your hardware, what is already set correctly, and what is worth changing.</sub>

</div>

## Quick start

1. **Install.** Download the setup (`.exe`) from the [latest release](https://github.com/zCrxticxl/ad-hyperoptimize/releases/latest) and run it. An MSI is available too.
2. **Check.** Start the app, confirm the administrator prompt and open **Dashboard → System Health Check**. The check does not change your settings.
3. **Optimize, if you want to.** **Optimize → Optimize My PC** shows a preview. Only what you approve is applied.
4. **Undo.** **Recovery & Settings → History & Reports** lists recorded changes and restores supported ones.

## What do you want to do?

| Goal | Where to start |
|---|---|
| Check that your monitor and RAM run at full speed | System Health Check |
| Find settings worth changing on this PC | Optimize My PC |
| Look into stutter | Gaming diagnostics, Latency (Expert mode) |
| Compare FPS before and after a change | Benchmark |
| See what is different since your PC last ran well, or whether a change was reversed | It worked yesterday |
| Free up space and remove preinstalled apps | Cleanup, Remove Bloatware |
| Reduce background processes, with a preview and undo | Processes |
| Stop programs from starting with Windows | Startup |
| Limit telemetry and Windows AI features | Privacy |

A search field finds every tool and many single settings, such as "HAGS". Beginner mode hides the special tools, Expert mode shows everything. The app is available in 9 languages.

<table>
<tr>
<td width="50%"><img src="assets/screenshot-optimize-my-pc.png" alt="Optimize My PC: preview, approval, verified result"/></td>
<td width="50%"><img src="assets/screenshot-optimize.png" alt="Optimize: only what fits this PC, with classification, state and undo"/></td>
</tr>
</table>

## Features

- **Advice for your hardware.** Each optimization is rated for your PC: correctly configured, recommended, optional, not applicable or needs review. You also see whether a change was verified, needs a restart or failed.
- **Gaming checks.** Refresh rate, RAM speed, windowed game optimizations, VRR and Resizable BAR on NVIDIA. RAM speed can only be compared when the module's part number identifies the kit.
- **Tuning.** Power plans, GPU settings, Game Booster, boot options and profiles.
- **Monitoring.** Live usage, temperatures, drive health, and CPU, memory and disk benchmarks with history.
- **Cleanup and control.** Disk Analyzer, Uninstaller, Registry cleaner, Startup, Services, Scheduled tasks, Processes, Drivers and Updates.
- **Privacy and security.** Telemetry, advertising ID, activity history, Defender, firewall, unsigned drivers and the hosts file.

## Will it give me more FPS?

It depends on your PC, and the app does not promise it. If everything is already set up well, there may be nothing to gain. The findings score shows how many issues were found. It is not a performance score.

You can measure it yourself: record at least three runs before and three after a change with **PresentMon, CapFrameX or NVIDIA FrameView**, then import the files. The app compares average FPS, 1 % and 0.1 % lows and flags differences within the estimated measurement uncertainty or below 1 %. It does not record frames itself.

## Safety, undo and privacy

- **Nothing is applied without your approval.** If you turn on automation, such as Game Profiles, it works on its own from then on: Game Profiles switches the power plan when a game starts. Turning off Defender always asks for confirmation.
- **What you can undo:** Journaled registry and service startup tweaks record the previous value before applying the change. Session recovery checks the current value before restoring it and flags conflicts. It cannot restore permanently deleted files.
- **Where recovery data lives:** The elevated app stores its undo journal and registry backups in `%ProgramData%\ADHyperOptimize`, protected against writes by standard users. System-wide changes require administrator rights.
- **Cleanup and leftovers.** The Uninstaller and Registry cleaner back up registry entries before removing them. The Uninstaller renames selected leftover folders in place to `*.AD-backup-*`. It leaves their contents there and does not offer individual leftover files for removal. File deletions through Cleanup and Disk Analyzer are permanent.

### Network access

- **Automatic.** About three seconds after startup, the app checks GitHub for an update. It sends no usage telemetry.
- **On demand.** WinGet and Windows Update use their configured sources. The network diagnostic pings Cloudflare. The gaming network test pings your gateway when available, Cloudflare (`1.1.1.1`) and Google (`8.8.8.8`). The optional load test downloads up to 64 MiB from `speed.cloudflare.com`. The DNS benchmark asks your current IPv4 resolver when available, Cloudflare, Google and Quad9 (`9.9.9.9`) to resolve `example.com`.
- **External links.** Driver and shopping links open vendor or retailer sites in your browser. The Shodan link includes the selected IP address in the URL, so Shodan receives it.

<details>
<summary><b>Update signature verification</b></summary>

The in-app updater verifies every package against a minisign key embedded in the app. This is separate from the missing Windows signature. The public key fingerprint is:

```
75A816CD47EDE457
```

If this fingerprint ever changes in a release, treat it as a supply-chain warning and verify through a second channel before updating.

</details>

## Help and community

Questions, bug reports and suggestions: [**Discord**](https://discord.gg/vFaKsVuxKP) or [open an issue](https://github.com/zCrxticxl/ad-hyperoptimize/issues). Please report security issues privately as described in [SECURITY.md](SECURITY.md).

<a href="https://www.buymeacoffee.com/zCrxticxl"><img src="assets/buy-me-a-coffee.svg" alt="Buy me a coffee" width="210" height="46" /></a>

## Build from source

<details>
<summary><b>Prerequisites and build steps</b></summary>

1. [Rust](https://rustup.rs), current stable MSVC toolchain (`rustup default stable-msvc`).
2. [Node.js](https://nodejs.org): CI uses 20.19.0. For a newer LTS, use 22.12+ in the 22.x line or Node 24 LTS.
3. Visual Studio Build Tools, "Desktop development with C++"
4. Microsoft Edge WebView2 Runtime

```powershell
git clone https://github.com/zCrxticxl/ad-hyperoptimize.git
cd ad-hyperoptimize
npm ci

npm run tauri dev     # development with hot reload
npm run tauri -- build -- --locked   # NSIS .exe + .msi in src-tauri/target/release/bundle/
```

After `npm ci`, run the [Quality workflow](.github/workflows/quality.yml) checks from the repository root in PowerShell:

```powershell
npm run build
npm test
./scripts/release/tests/Release.Tests.ps1
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo check --manifest-path src-tauri/Cargo.toml --locked
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo clippy --manifest-path src-tauri/Cargo.toml --locked -- -D warnings
```

</details>

<details>
<summary><b>Architecture</b></summary>

- `src/`: React + TypeScript frontend. `App.tsx` (sidebar shell and search), `api.ts` (typed Tauri commands), `pages/` (one file per tool).
- `src-tauri/src/`: Rust backend. The key modules:

  | Module | Role |
  |---|---|
  | `tweaks.rs` | Tweak catalog, live state detection, apply/undo |
  | `optregistry.rs` | Evidence class, applicability rules and retirement for every tweak |
  | `optimizer.rs` | System Health Check, Optimize My PC, verification, gaming setup checks |
  | `safety.rs`, `statestore.rs` | Journal, backups, restore points, protected state folder |
  | `recovery.rs` | Session timeline, conflict checks and restoration of supported changes |
  | `ps.rs` | PowerShell bridge (strict quoting, timeouts) |
  | `frametime.rs` | Frame-time CSV import and before/after comparison |

**Adding an optimization:** add a `Tweak {}` entry in `tweaks.rs` and an entry in `optregistry.rs` with its evidence class, purpose and applicability rules. A test fails if either is missing.

See the [release process](docs/RELEASING.md) and [Windows signing information](CODE_SIGNING.md).

</details>

## License

AD HyperOptimize uses the [PolyForm Noncommercial License 1.0.0](LICENSE-noncommercial). It permits noncommercial use and lists other permitted uses. If you share copies, include the terms or their URL and the required notices. For uses outside the license, see [commercial licensing](COMMERCIAL-LICENSING.md).

<div align="center">
<sub>Built with 🦀 + ⚡ by <a href="https://github.com/zCrxticxl">Adrian (zCrxticxl)</a>. Also see <a href="https://github.com/zCrxticxl/adhyper-linux">adhyper-linux</a> and <a href="https://github.com/zCrxticxl/adrice">adrice</a>.</sub>
</div>
