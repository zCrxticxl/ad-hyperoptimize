<div align="center">

<img src="assets/banner.svg" alt="AD HyperOptimize" width="100%"/>

# ⚡ AD HyperOptimize

**Check your Windows gaming setup, measure performance, and track what you change.**

Start with System Health Check for recommendations based on your hardware and Windows settings. After an optimization, open **Reports** to compare recorded settings with their current values and undo supported changes.

[**Download for Windows 10/11 (x64)**](https://github.com/zCrxticxl/ad-hyperoptimize/releases/latest) · [What's new in v1.9.3](CHANGELOG.md#v193---what-changed-pc-card-and-deeper-cleanup)

[![Stars](https://img.shields.io/github/stars/zCrxticxl/ad-hyperoptimize?style=for-the-badge&logo=github&color=7c5cff&labelColor=0b0d14)](https://github.com/zCrxticxl/ad-hyperoptimize/stargazers)
[![License: source-available, non-commercial](https://img.shields.io/badge/license-source--available%2C%20non--commercial-38bdf8?style=for-the-badge&labelColor=0b0d14)](#license)
[![Last commit](https://img.shields.io/github/last-commit/zCrxticxl/ad-hyperoptimize?style=for-the-badge&color=4ade80&labelColor=0b0d14)](https://github.com/zCrxticxl/ad-hyperoptimize/commits)
[![Discord](https://img.shields.io/badge/Discord-join-5865F2?style=for-the-badge&logo=discord&logoColor=white&labelColor=0b0d14)](https://discord.gg/vFaKsVuxKP)

![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows11&logoColor=white)
![Tauri 2](https://img.shields.io/badge/Tauri-2-FFC131?style=flat-square&logo=tauri&logoColor=black)
![Rust](https://img.shields.io/badge/Rust-backend-F74C00?style=flat-square&logo=rust&logoColor=white)
![React](https://img.shields.io/badge/React%2018-TypeScript-61DAFB?style=flat-square&logo=react&logoColor=black)

<img src="assets/screenshot-health-check.png" alt="System Health Check: system overview, optimization status, gaming setup checks and recommendations" width="90%"/>

<sub>The System Health Check on a real PC: detected hardware, what is already correct, and what is worth changing.</sub>

<a href="https://www.buymeacoffee.com/zCrxticxl"><img src="assets/buy-me-a-coffee.svg" alt="Buy me a coffee" width="210" height="46" /></a>

</div>

## What's new in v1.9.3

- **What changed?** lists driver, Windows, app, startup and settings changes since the PC last ran well. Changes made with the app can be undone from there.
- **PC card** creates an image with your hardware, benchmark results and FPS before and after.
- **Cleanup** covers the Recycle Bin and the caches of Opera, Discord and Steam. **Debloater**, **Services** and **Scheduled tasks** recognize more bloat.
- **Startup** lists the startup tasks of all Store apps. **Updates** installs only the drivers you select. The **hardware monitor** also reads AMD and Intel graphics.
- Messages are easier to understand, and many pages load faster.

See the [full changelog](CHANGELOG.md#v193---what-changed-pc-card-and-deeper-cleanup).

## Previously in v1.9.2

- **Health Score** checks the actual Windows drive and marks incomplete scans in the dashboard and reports.
- **Disk Analyzer** verifies a remaining copy before deleting duplicates. **Organizer** lets you retry an undo after clearing a file conflict.
- **Quick Boost** checks the selected process's start time. Frame-time imports keep separate processes and swap chains apart.

## Previously in v1.9.1

Open **Privacy Center → Windows AI & tracking** to review local AI access, personalized offers, speech recognition, typing, search history and cloud search. Select a category to limit the changes. Inspect the confirmation list before applying. Personal dictionary changes require a separate decision because Windows may clear learned words.

The diagnostic data deletion shortcut opens Windows Settings. Only the **Delete** button in Windows sends the request to Microsoft.

## Previously in v1.9.0

- **Windows tools** help you track file locks, watch folders, edit DNS and hosts entries, and customize Explorer and Run shortcuts.
- **Game diagnostics** show loaded overlays, Vulkan layers, crash events and mod logs. You can also configure OpenRGB at sign-in and manage playback devices.
- **System settings** include Copilot startup controls, privacy policies, browser cache cleanup and a clearer Windows system file check log.
- **Automation** lets you validate and apply a JSON list of catalog settings from the command line.

## What it does

### Check
- **System Health Check.** Reads the Windows build and support status, the CPU and its traits (hybrid P/E cores, dual-CCD X3D), the GPU and driver date, RAM, storage, free space, power plan, page file and Defender state. Each optimization gets a verdict for this exact PC: correctly configured, recommended, optional, not applicable, or needs review.
- **Gaming setup checks.** Review:
  - monitor refresh rate compared with the maximum available at the current resolution
  - RAM speed compared with the kit rating, when the module part number identifies it
  - *Optimizations for windowed games* and VRR settings
  - Resizable BAR on NVIDIA
- **Findings.** Covers disk space, SMART, drivers, startup load, temperatures and event logs. The findings score is defined as "100 minus weighted findings". It is not a performance score.

### Optimize
- **Optimize My PC.** Preview and approve low-risk recommendations, such as turning Game Mode back on or restoring TCP auto-tuning if it was disabled. Results distinguish verified changes from ones that need a restart, failed, or could not be verified.
- **Optimize.** Shows only the optimizations that fit your PC, grouped as *Recommended*, *Gaming* and *System*. Everything else stays available under *Advanced* with its honest classification.
- **Power plans, GPU tweaks, Game Booster, boot options and profiles.** Use latency analysis (DPC/ISR counters and WPR traces) to investigate stutter.

<table>
<tr>
<td width="50%"><img src="assets/screenshot-optimize-my-pc.png" alt="Optimize My PC: preview, approval, verified result"/></td>
<td width="50%"><img src="assets/screenshot-optimize.png" alt="Optimize: only what fits this PC, with classification, state and undo"/></td>
</tr>
</table>

### Measure
- **In-game FPS comparison.** Import frame-time captures from **PresentMon, CapFrameX or NVIDIA FrameView** before and after a change. The app compares average FPS, 1 % and 0.1 % lows, taking run-to-run variation into account. It does not capture frames itself, and it tells you when the difference is within noise or there are too few runs.
- **Benchmarks** for CPU, memory and disk, with history. **Live monitor** and **sensors** (temperatures, SMART).

### Clean up and control
- **Cleanup, Disk Analyzer and Debloater** help reclaim space. The **Uninstaller** backs up registry leftovers before removing them; leftover files and folders are deleted without a backup. The **Registry cleaner** creates `.reg` backups. The **Context menu cleaner** manages Explorer menu entries.
- **Startup**, **Services** (core Windows services are protected from being disabled), **Scheduled tasks**, **Processes**, **Drivers**, **Updates**.
- **Privacy Center** (telemetry, advertising ID, activity history, …) and **Security Center** (Defender, firewall, unsigned drivers, hosts file). Nothing changes without an explicit click. Turning off Defender always asks for confirmation.

**Navigation:** a sidebar with 8 sections, every tool as a tab, and a global search that also finds individual settings (e.g. "HAGS"). There are Beginner and Expert modes and 9 languages.

## Recovery and privacy

- **What you can undo:** Journaled registry and service startup tweaks record the previous value before applying the change. Session recovery checks the current value before restoring it and flags conflicts. It cannot restore permanently deleted files.
- **Where recovery data lives:** The elevated app stores its undo journal and registry backups in `%ProgramData%\ADHyperOptimize`, protected against writes by standard users. System-wide changes require administrator rights.
- **Network access:** The app has no usage telemetry. The in-app updater contacts GitHub; Windows Update and WinGet checks use their configured sources. When you start the gaming network test, it pings your gateway (if available), Cloudflare and Google. Enabling the load test also downloads up to 64 MiB from Cloudflare.

## Get it

Download the Windows x64 setup (`.exe`) or MSI from the [latest release](https://github.com/zCrxticxl/ad-hyperoptimize/releases/latest). If AD HyperOptimize is already installed, you can use the in-app updater.

The [v1.9.3 installers](https://github.com/zCrxticxl/ad-hyperoptimize/releases/tag/v1.9.3) have no Windows Authenticode signature, so Windows may show an unknown publisher. The release includes `SHA256SUMS.txt` for checking downloads. The in-app update is signed separately with the existing Tauri updater key. See [how to verify an installer](CODE_SIGNING.md#verify-a-downloaded-installer).

### Update signature verification

The built-in updater verifies every package against a minisign key embedded in the app. The public key fingerprint is:

```
75A816CD47EDE457
```

If this fingerprint ever changes in a release, treat it as a supply-chain warning and verify through a second channel before updating.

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
npm run tauri build   # NSIS .exe + .msi in src-tauri/target/release/bundle/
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

AD HyperOptimize is **source-available under a non-commercial license**, which GitHub shows as license "other". Personal and other non-commercial use is allowed. Commercial use, redistribution in paid offerings, and enterprise deployment need a separate agreement; see [COMMERCIAL-LICENSING.md](COMMERCIAL-LICENSING.md) and [LICENSE-noncommercial](LICENSE-noncommercial).

Security issues: please report them privately as described in [SECURITY.md](SECURITY.md).

## Community & support

Questions, bug reports, suggestions: [**Discord**](https://discord.gg/vFaKsVuxKP) or [open an issue](https://github.com/zCrxticxl/ad-hyperoptimize/issues).

<div align="center">
<sub>Built with 🦀 + ⚡ by <a href="https://github.com/zCrxticxl">Adrian (zCrxticxl)</a>. Also see <a href="https://github.com/zCrxticxl/adhyper-linux">adhyper-linux</a> and <a href="https://github.com/zCrxticxl/adrice">adrice</a>.</sub>
</div>
