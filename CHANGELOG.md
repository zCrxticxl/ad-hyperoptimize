# Changelog

All notable changes to AD HyperOptimize are documented here. The in-app
changelog is generated from this file, and each GitHub release uses the matching
section below as its release notes.

## Unreleased

### Fixed
- "Still in effect?" now also compares changes made before v1.8.0 instead of listing them as "Could not check". They can be reviewed but not set again there, because the Windows account was not recorded back then.
- "Still in effect?" no longer reports startup entries and tasks that you turned off and that have since been removed. Settings that cannot be checked are named once and in your language, and long names no longer hide the status.

## v1.9.4 - Process levels, setting checks and clearer navigation

### Highlights
- **Process levels:** reduce background processes in four levels or with your own selection. You see a preview first and can undo the level.
- **Still in effect?** checks whether Windows or another program reversed your changes.
- **New Processes page:** programs, Windows services, drivers and Windows are shown separately, with stronger protection for important processes.
- **Clearer navigation:** Optimize now has six tabs, and the search also finds Expert tools.
- **Safer deletion:** confirmations are canceled when the selection or scan changes.
- **Important fixes to undo and Registry Cleaner:** two errors could delete more of the registry than intended. Update before you use Registry Cleaner or undo a reset under "Leftovers of other optimizers".

### New: fewer background processes in levels
- Processes: choose Remove bloat, Balanced, Gaming, Ultra Performance or your own selection. Each level contains the previous one, and every entry can be deselected.
- A preview always comes first: estimated number of processes and memory, what changes, what no longer works, risks and whether a restart is needed.
- Features that are in use, or whose use cannot be detected, are not preselected, and the reason is shown.
- Ultra Performance needs a separate confirmation and offers a restore point. It can also combine Windows services into fewer processes; the effect depends on the PC and shows after a restart.
- After applying you see the result of every entry and which services are still running until restart. Undo the whole level here, or single changes in the history. Moving to a lower level only restores what this page changed.
- Compare a 15-second baseline with a measurement after restart. The report shows processes, service hosts, RAM and CPU and flags different programs and uptimes.

### New: still in effect?
- It worked yesterday checks the latest open changes against current settings. Review differences, ignore a specific value or explicitly set a supported change again with undo.
- The Debloater now records successful package removals so apps that return can be flagged. Earlier removals are not covered.

### New settings against clutter
- Balanced adds controls for Edge background mode and reopening apps at sign-in. Edge background extensions and notifications stop after closing Edge, and restartable apps stay closed after a restart.
- Privacy adds individual switches for Explorer sync notices and silent installation of suggested apps. The latter is undocumented and unverified on current Windows 11. Supported Windows 11 editions can also hide personalized website recommendations in Start.

### Processes and services
- The process list is grouped by program and has search and filters. It also shows how a program starts and whether you can close it.
- "End now" and "No longer start automatically" are separate. Programs are first asked to close, so they can ask about unsaved work. Forcing them to close needs a second click.
- Security, anti-cheat, sign-in, audio, network and graphics driver processes and services are protected from being ended or turned off in more cases. Services that protected ones depend on are guarded too.
- A process is only ended if it is still the one that was shown, even if Windows has reused its number.
- Removing a permanent process priority can be undone. Undo also finds changes interrupted by a crash.
- Services lists every service before bulk disabling, including those hidden by search.

### Navigation and layout
- Optimize groups all ten tools into six tabs, with a shortcut to game profiles.
- Tabs scroll into view, support arrow keys, Home and End, and open tools at the top.
- The sidebar and header adapt to display scaling and use consistent mode names.
- Beginner search includes Expert tools with a prompt before switching. Escape clears search.
- The tutorial starts with the system check and folds away when a tool opens.
- System Check links status counts to results and shows recommendations earlier. Dashboard puts critical findings and backup advice for failing drives first.
- Long service, task and process lists keep filters and column headers visible.
- Optimization switches show state, risk and restart needs. Profiles show active counts and individual states.
- The activity log shows readable names and keeps technical commands in the details.
- Improved control labels, keyboard access, contrast and German page text.

### Safer deletion
- Cleanup, Debloater, Disk Analyzer and Registry Cleaner cancel confirmations when selections or scans change.
- Registry Cleaner lists every selected entry and counts hidden ones. Disk Analyzer shows paths and suggests keeping the oldest duplicate.
- Cleanup separates space requiring admin rights and lets you retry failed scans.
- Debloater shows which accounts each removal affects.
- Uninstaller separates leftovers for programs with the same name and hides ambiguous paths.
- Restore Points keeps action messages, distinguishes access errors from empty lists and warns that deletion is permanent.

### Important fixes: registry, undo and deletion
- Undoing a reset under "Leftovers of other optimizers" could replace a whole registry key. It now restores only the one value, also for changes made with earlier versions.
- Registry Cleaner could remove a whole autostart key because of an entry without a name. It now deletes a key only for uninstall and App Paths entries.
- Registry Cleaner restores single values with their original type, skips values changed since then and asks before every restore. Backups from earlier versions import whole keys and say so first. Folders that cannot be read no longer count as missing.
- Uninstaller leftovers used by other programs are left alone. Folders are renamed as a backup in the same place instead of being deleted, so they still use disk space until you remove them.
- Cleanup empties only the default temporary folder of your account. A temporary folder moved elsewhere is skipped.
- Disk Analyzer checks that a file, folder or drive is still the scanned one before deleting, and warns that folders are deleted with everything inside.
- The Organizer moves only what the current preview shows and leaves .ts files alone, because they can be videos or code.
- Undo continues after a partial failure, keeps newer changes and restores rare registry value types. If the permissions of the history folder cannot be read, the app stops instead of setting the history aside.
- Undoing a profile keeps settings you changed later.
- Page file changes are checked afterwards and reported as failed if Windows did not accept them. An existing timer task is no longer overwritten.
- High-risk GPU tweaks need a separate confirmation.
- Some programs were located through values a normal user could change. WinGet, OneDrive and Defender are now located through protected Windows settings or fixed folders, and OneDrive starts without admin rights.

### Fixed
- Game Booster checks that a program is still the same one before ending it or changing its priority. It keeps a power plan you chose yourself and restores only for the Windows account that started the boost.
- Pre-game check reports what could not be paused. Resizable BAR can be undone even when it is off in the BIOS.
- Game profiles do not switch the power plan if the battery state is unknown, and show the plan that is really active.
- Process levels keep the personal changes of each Windows account apart, and an incomplete scan no longer undoes earlier changes. Beginner mode offers the first two levels.
- Privacy shows partly applied settings, keeps your own feedback interval on reset and asks before individual switches.
- Debloater reads the state of its switches again. One unreadable setting no longer affects the others.
- WinGet checks share one query and stop after two minutes. A failed check for app updates no longer claims you have the latest version.
- Live Monitor shows correct network speed and CPU use per process.
- Graphics card, memory and VRAM detection is more accurate, also with two graphics cards. RAM advice stays within the rated speed and gives no steps when the speed is unknown.
- FPS measurements keep long stutters, handle quoted CSV fields and count skipped rows. Damaged history files are reported and left unchanged.
- PC Configurator rates equal hardware equally and removes parts that do not fit together.
- The PCIe test shows a result only if the graphics card was really under load.
- Unsaved hosts edits survive changing pages, and DNS changes block switching tabs until they finish.
- Latency, scheduled tasks, health checks and context menu handle failed reads and changes that are still running.
- Reports use the current scan data and say when the change history cannot be read.
- Spanish, French, Portuguese, Polish, Russian, Turkish and Swedish cover many texts that were still English, including process levels.
- App update checks repeat once after an internal WinGet error and offer a retry.
- Services you turned off on the Services or Processes page are not listed as retired settings to reset.
- Optimize My PC distinguishes failed, partial, unchanged and verified results.
- Security distinguishes unknown protection and driver states and requires admin access for bulk hosts changes.
- Timer buttons show the requested 0.5 ms and 1 ms values.
- Game Booster explains each boost and warns about losing unsaved work when ending programs.
- Live charts use consistent network units and show the recorded period. Missing temperatures are labeled.
- PC Configurator waits for complete hardware data before ranking upgrades.
- Dashboard waits for scan results before showing finding counts.
- Services, Startup, profiles, report checks, context menu, hardware and benchmark history show read errors and offer a retry.
- Windows repair follows the recommended command order and marks optional cleanup.
- Game profiles distinguish power plans from in-game recommendations.
- Privacy names the category-wide action.
- Corrected the shader cache tip for Escape from Tarkov. Clearing the cache can cause stutter while shaders recompile.

## v1.9.3 - What changed, PC card and deeper cleanup

### Highlights
- **What changed?** shows what is different since your PC last ran well.
- **PC card** turns your hardware and results into an image you can share.
- **More to clean up:** Recycle Bin, Opera, Discord and Steam caches, 13 more removable apps and more background services and tasks.
- **More control:** Store apps in the startup list, single driver updates and undo for scheduled tasks.
- **Easier to read and faster:** clearer messages, calmer colors, more German descriptions and shorter loading times.

### New: What changed?
- See what changed since the PC last ran well: graphics and other drivers, Windows updates, apps, startup entries and settings, sorted by day.
- Graphics drivers and Windows updates are marked as the first things to check.
- Undo changes made with this app and switch startup entries directly from the timeline. Other entries open the matching tool.
- Mark the current state as good and compare with it later. Startup entries, settings and previous versions are recorded from the first start of this version.

### New: PC card
- Create an image with your hardware, benchmark results and FPS before and after, then copy it or save it as a PNG.
- Choose a title, one of four colors and which results are shown. Serial numbers, PC name and user name are not added.
- FPS differences within measurement noise are labelled as such and not shown as a gain.

### Remove bloat
- Debloater: 13 more optional apps can be removed: Clipchamp, Feedback Hub, Dev Home, Outlook (new), Power Automate, Microsoft To Do, Bing Search, Phone Link, Sticky Notes, Quick Assist, Microsoft Copilot, Microsoft 365 Copilot and Widgets. Only Clipchamp, Feedback Hub and Dev Home are included in "Select recommended".
- Services: Windows Media Player network sharing, Wallet and Work Folders are now listed as bloat.
- Services: the Windows AI component host, Windows Health and Optimized Experiences, and Usage and Quality Insights are listed too. They can only be disabled one by one.
- Services: entries that "Disable all bloat" leaves alone are now labelled.
- Scheduled tasks: detect the renamed Microsoft Compatibility Appraiser Exp task, sustainability telemetry and feature usage reporting.
- Scheduled tasks: disable all known bloat tasks with one button. The tasks are listed before you confirm and can be turned back on one by one.
- Optimize: turn off Click to Do and the AI features in Paint. Both can be undone.

### More complete tools
- Cleanup: six more categories: Recycle Bin, Opera and Opera GX, Discord, the Steam browser cache, the Steam shader cache in all libraries and unpacked AMD driver setup files. The graphics shader cache also covers more NVIDIA and AMD folders. Nothing is preselected, and emptying the Recycle Bin is announced separately before you confirm.
- Startup: startup tasks of all installed Store apps are listed with their names and can be turned on or off and undone from the history. Previously only Copilot was shown.
- Uninstaller: apps installed only for your account, such as Discord or Brave, now have a button that opens the Windows app list. Previously they were refused after the click.
- Updates: choose which drivers from Windows Update are installed instead of installing all of them.
- Hardware monitor: temperature, load, memory, fan speed and power for AMD and Intel graphics too, as far as the driver reports them. Fan speed is also shown for NVIDIA cards.
- Software installer: NVIDIA App replaces the discontinued GeForce Experience. NVIDIA App, AMD Software, Intel Graphics Software and the Xbox app open their official page because winget does not offer them.

### Navigation
- Sections and tabs are sorted by usefulness: common tools come first, special ones last. Cleanup and Monitoring moved up in the sidebar.
- Clicking a section opens its most useful tool, for example Startup under System and What changed? under Recovery.

### Faster
- Optimize, Optimize My PC, leftover checks, Security, Cleanup, the full scan and scheduled tasks load faster because Windows is queried directly or in parallel.
- Search shows each result as soon as it is found and no longer waits for the slowest list.
- Pages appear sooner after a click.

### Easier to understand
- Error messages show only the actual message. Script positions and error codes from PowerShell stay in the activity log.
- German: descriptions of services, scheduled tasks, context menu entries, cleanup categories, profiles, boot options and registry findings are translated, as are many result messages.
- All other languages: messages that appeared in German by mistake are now in English.
- Several failures are listed one per line instead of in one long text.
- Calmer colors: duplicates, active bloat services and a low number of privacy settings are no longer shown in red.
- History and What changed? show translated names of settings.

### Fixes
- Uninstaller: Chromium-based apps such as Chrome, Brave, Edge and Copilot no longer report an error when the removal succeeded and only a restart is needed.
- Windows repair: recognize German DISM results, including damage that cannot be repaired, and clear an old warning after a successful repair and a clean scan.
- Windows repair: corrected the recommended order of the repair steps.
- Debloater: show an error when Windows denies access to the app list and no longer claim that nothing is left to remove.
- Debloater: removed apps are no longer reported as skipped when Windows already deleted the copy for new users. The result is a short green message; if an app could not be removed, its name is shown and the technical reason is under Details.
- History: changes to scheduled tasks show their state before and after and can be undone directly. Previously the undo button had no effect on them.
- History: entries that are fine no longer show an orange warning. Short hints explain what to do, and task, service and startup entries are named in German.
- Scheduled tasks that never ran no longer show a last run in 1999.
- The section tabs no longer show a stray scrollbar.
- Software installer: MSI Afterburner, FurMark and Mumble can be installed again. The final message counts only apps that were really installed.
- Game profiles: automatic switching and the default preset are kept after restarting the app.
- Drivers, disk health, running games and background programs: a failed query is shown as an error with a retry button instead of an empty list.
- Hardware monitor and software installer: translated texts that were always shown in English.
- Buttons that open Windows Update, Device Manager or Windows Settings report an error instead of doing nothing.

## v1.9.2 - Health Score, file safety and game diagnostics

### Dashboard and reports
- Check free space on the drive where Windows is installed and interpret disk health and media types correctly.
- See when a scan is incomplete. Known issues still contribute to the Health Score. If a partial scan finds no issues, the score stays unavailable.
- Reports distinguish partial changes from completed changes and no longer show an unavailable score as 0/100.

### Disk Analyzer and Organizer
- Recheck duplicate files before deletion and keep a matching copy open until the operation finishes.
- Verify files copied across drives before removing the source. Use File Explorer for moving folders across drives.
- Retry interrupted Organizer moves after resolving conflicts. Windows short directory names are supported.

### Gaming and Windows
- Quick Boost tracks the selected process by ID and start time. Frame-time imports separate processes and swap chains.
- Session analysis counts repeated processes once per second. Latency tools can reconnect to the app's active Windows Performance Recorder trace.
- Correct Windows servicing dates, including Windows 11 26H1 and 26H2. Windows 10 checks no longer assume Extended Security Updates enrollment.
- Retry software detection when WinGet becomes available. Failed update checks are reported separately from an empty update list.

## v1.9.1 - Windows AI and tracking controls

### Privacy Center
- Block local Windows text and image generation on supported PCs. The device switch affects all users. Cloud AI services are separate.
- Control website language access, account notifications and suggested content in Windows Settings.
- Manage online speech recognition, the personal dictionary and optional typing diagnostics independently.
- Stop saving local search history and choose separately whether Windows Search includes personal or work and school cloud content.
- Turn off local Diagnostic Data Viewer recording. Open Diagnostics & feedback to request deletion of data sent to Microsoft. Windows handles the final confirmation.

### Status and recovery
- Check both current and legacy Windows values for personalized offers, the advertising ID and typing personalization.
- See partial, unavailable, managed and unreadable settings. Apply only pending items in the current selection and confirm dictionary changes separately.
- Verify new settings after writing and restore captured original values. Changing the dictionary setting may erase learned words that cannot be restored.

## v1.9.0 - Windows tools and game diagnostics

### Windows tools
- Find which apps hold a file open, watch a folder for changes and export the activity as CSV.
- Test a host with ping, configure DNS per adapter and edit the hosts file with backups and conflict checks.
- Add Explorer menus and Run aliases, edit PATH and manage reversible launch restrictions.
- Export a sample JSON configuration, validate catalog IDs and apply a configuration from an administrator terminal.

### Gaming and audio
- Watch overlay changes for a selected game window, inspect Vulkan layers and open Steam properties for individual games.
- Check game storage, Windows crash events, minidumps and mod logs. Compare game folders with Defender settings.
- Select an OpenRGB profile for sign-in and enable or disable individual Windows playback devices.

### System and privacy
- Find the standalone Copilot sign-in task in Startup and search. Organization-managed settings remain read-only.
- Configure Office diagnostics, the Edge sidebar, legacy Copilot, Recall and the hardware clock. Repair local restrictions on Windows tools.
- Clear browser caches for Chrome, Edge, Brave and Firefox. Review clearer German descriptions of setting scope and effects.
- Read the final Windows SFC message in the health log and see when a result is inconclusive.

### Maintenance
- Update Vite to 8.4.4 and Rolldown to 1.5.1 to address CVE-2026-140097 in the development server.
- Update serde_json to 1.0.157 to address three RustSec advisories in JSON processing.
- Fix release verification on systems that use German date formats.

## v1.8.0 - Recovery timeline and gaming diagnostics

### Recovery
- Group journaled changes into sessions and show before, target and current registry/service values in Reports.
- Restore supported session changes with conflict checks and persisted partial progress; preserve newer changes and show unsupported command records explicitly.
- Keep profile and optimizer changes in one recovery session and serialize service-state capture with other changes.

### Gaming diagnostics
- Add a display and latency assistant with advice for refresh rate, VRR, VSync, frame limiters, Reflex/Anti-Lag and frame generation.
- Add user-started network diagnostics for latency, jitter and packet loss, with an optional bounded download test and cancellation.
- Distinguish unknown display capabilities from unsupported ones and ignore stale display responses.
- Show missing hardware readings as unknown and omit upgrade estimates that depend on those readings.

### PowerShell and Defender
- Stop overriding execution policy for inline PowerShell commands.
- Run Defender Quick Scan through the bounded command bridge instead of a nested detached process.
- Verify Defender preference changes by reading them back and retain restore records when the outcome is uncertain.

### Cleanup
- Keep scans, filters and selections when switching Disk Analyzer tabs or drives. Refresh affected views after files are moved or deleted.
- Skip system folders and linked directories during duplicate scans, compare full file hashes before reporting matches, and show when the scan could not cover every file.
- The duplicate finder blocks deletion when every file in a group is selected, including if the selection changes during confirmation.
- Fix canonical Windows paths being rejected during per-user cleanup, which left shader caches untouched while reporting zero deleted and zero skipped files.

### Navigation and troubleshooting
- Add a guided tour and an in-memory activity log for troubleshooting app commands. Technical process capture is optional.

### Release tooling
- Require timestamped Windows signatures and signature verification before publication.
- Add a documented Defender scan gate, artifact hash checks and draft-release verification before publishing.
- Add a verification-only workflow mode. Signed release validation still requires a configured signing provider and a dedicated Defender-active Windows runner.

### Windows downloads
- The v1.8.0 x64 installers were packaged separately and have no Windows Authenticode signature. The in-app update is signed with the existing Tauri updater key. No Windows 10/11 VM installation test was performed for this release.

## v1.7.2 - Recovery, security and navigation fixes

### Recovery and reliability
- Serialize journaled transactions across app processes and prevent rollback deadlocks in scheduled tasks and GPU undo.
- Preserve the original power plan across overlapping Quick Boosts and prevent conflicting game-profile ownership across app instances.
- Validate process creation time before restoring priorities; refuse unsafe PID-only restoration from legacy Quick Boost records.
- Keep recording samples after a failed save so persistence can be retried.
- Keep game-profile recovery available after failed restoration and respect subsequent manual power-plan changes.

### Security
- Update the updater dependency to resolve zip 9.5.0 and its security fixes.
- Pin cleanup roots during deletion and retain empty directories instead of using a race-prone directory sweep.
- Contain checked commands and descendants in Windows job objects, including inherited-output timeouts.
- Verify applications are no longer installed before offering or deleting their leftovers.
- Restrict journal-less registry undo to the affected values and derive broker pipe permissions from the requesting user.

### Interface
- Keep action feedback visible until operations finish and preserve WPR controls across navigation and cancellation failures.
- Distinguish same-name startup entries and scheduled tasks in search results and focus the selected row.
- Stop late hardware-monitor responses from restarting polling after leaving the page.
- Await actual software-installation and self-update completion before allowing navigation or showing restart controls.
- Correct disk-selection handling, restore-point deletion and recovery controls for active boosts.

### Validation
- Automated Windows backend tests and mocked frontend interaction tests cover recovery, navigation, process containment and transaction locking.
- Elevated end-to-end workflows on disposable Windows 10/11 VMs were not run for this release.

## v1.7.1 — Gaming diagnostics, Deep check, ReBAR per game

### New: Gaming diagnostics (Monitoring & Benchmark)
- Before you play: shows what competes with a game right now (Windows Update, Defender scan, indexing, .NET optimization, sync, updaters) and pauses what can be paused safely until you resume.
- Throttling (live): CPU power/temperature limit and the NVIDIA driver's own throttle reasons; power limit under load is shown as normal, thermal and hardware slowdowns as problems.
- Stutter log: records background activity every second while you play; with a PresentMon/CapFrameX/FrameView capture it shows what occurs noticeably often together with stutters.
- Display (connection, refresh rate vs. highest available, HDR, bit depth), mouse polling-rate test, audio format and virtual audio layers, and the drives your Steam/Ubisoft/Epic games are on.

### New: Deep check (Optimize)
- Hardware: RAM channel layout and slots, PCIe link of the GPU (measured under load) and NVMe drives, processor power-plan limits with reset, USB layout of mouse and keyboard.
- Windows and Ryzen update: shows whether the AMD branch-prediction optimization is installed on Zen 3 and newer.
- RAM tuning assistant: BIOS steps with target values for the detected kit (XMP/EXPO, FCLK 1:1), stability test and before/after measurement.
- Resizable BAR per game (NVIDIA): force ReBAR in the driver profile for games the driver does not whitelist, such as Rainbow Six Siege; the previous values are restored with the same switch.
- Leftovers of other optimizers: finds settings that hurt latency, stability or security (mitigations off, forced HPET, LargeSystemCache, prefetcher off, TDR off, disabled core services, timer tools) and resets them with undo.
- Interrupt affinity per GPU, network and USB controller (expert mode), with undo.

### Optimization and undo
- Latency: the deep trace now names the drivers behind DPC/ISR spikes, with advice per driver.
- Memory integrity (HVCI) can be turned off in expert mode, with a clear security warning and undo.
- Undo now works everywhere, also for changes made by older versions or other tools: values go back to the documented Windows default.
- One on/off switch style across the app: green means on.
- Restart as administrator from inside the app.
- File organizer: preview, categories, never overwrites, history with "Move back".

### Fixes
- Widgets: clear message when Windows (UCPD) blocks the setting, with the Group Policy route.
- "Open NVIDIA Control Panel" opened the Documents folder on DCH drivers.
- Boot: TESTSIGNING apply failed with Secure Boot on.
- Privacy and Debloater: changes failed when a value to remove was already absent.
- Restore points page crashed when no restore point existed.
- Windows inbox drivers were flagged as outdated.

### Highlights
- System Health Check: reads hardware and Windows settings and judges every optimization for this PC; gaming setup checks for refresh rate, XMP/EXPO, windowed-game optimizations, VRR and Resizable BAR.
- Optimize My PC replaces the Auto-Optimizer: preview, approval, apply, and every change read back from Windows before it is reported as done.
- Optimize shows only what fits this PC; tweaks without measurable benefit are retired and can be reset to their original values with one click.
- New navigation: a sidebar with 8 sections, every tool as a tab.

### Security
- PowerShell quoting closed against Unicode quote characters; wildcard-safe uninstaller leftovers with backups; junction-safe temp cleanup; open-path never launches programs.
- Undo history and backups now live in an admin-only folder; old data is migrated and validated.

### Honesty
- No tweak is presented as a proven FPS gain; myths and Windows defaults are labelled as such and retired.
- Clippy is enforced in CI (closes #2).

## v1.6.4 — Services overview, uninstaller privilege hardening

### Services Manager
- Services are now categorized by origin like scheduled tasks: anything whose executable lives outside the Windows directory is tagged and filterable as third-party (own tab, summary card, and badge), so installed-software services are immediately distinguishable from inbox ones.
- The one-card-per-service layout is replaced by a dense table — roughly three times as many services per screen, with description and bloat reason as hover tooltips and start-type/start/stop/restart controls inline.

### Security
- Closed an admin-escalation path in the App Uninstaller: the per-user (HKCU) uninstall list could be forged by user-level software, and executing such an entry through the cmd.exe fallback would have run it elevated. The fallback is now refused for per-user apps with a clear manual-uninstall message; quoted-exe and MsiExec uninstallers (the overwhelming majority) keep working.

### Fixes
- Host-target builds compile again (a Windows-only visibility attribute leaked into a cross-platform helper).

## v1.6.3 — Security & reliability hardening (external audit response)

An independent audit against v1.5.0 reported ~218 findings. All Critical and
High findings are closed in this release; the actionable Medium tier is done
as well.

### Security
- Every PowerShell child now runs with forced UTF-8 output encoding: localized Windows (CP1252, CP936, …) no longer corrupts service names, file paths and process names into replacement characters.
- MSI-mode toggle rejects wildcard device paths — a single `*` could have flipped MSI on every device, including the boot storage controller.
- Disk Analyzer, Uninstaller and file organization refuse symlink/junction paths and skip reparse points while scanning, so a link can never pull protected system folders into a delete or move.
- The debloater's restore script escapes every field of its state file and whitelists startup types.
- Hosts-file edits require administrator rights and serialize on a lock (no more lost-update races).
- Winget package ids are quote- and regex-escaped; scheduled-task and service identifiers reject wildcard characters.
- Force-revert no longer deletes registry values it cannot prove it created: it restores from the newest backup or refuses with the exact key path.
- Quick Boost validates the captured process priority and HAGS value before writing them back.
- The updater minisign fingerprint (75A816CD47EDE457) is now published in the README for out-of-band verification.

### Undo & journal engine
- Registry captures are type-faithful: exotic value types are restored in their original representation instead of being degraded or deleted.
- Interrupted applies no longer count as applied, and a partial undo resumes exactly where it stopped instead of re-running finished steps.
- Nagle undo is built from a per-adapter snapshot taken before the change: pre-existing custom values are restored verbatim, later-added adapters are never touched.
- Restore tokens are collision-proof; a failed backup now aborts instead of skipping silently; the power-scheme undo works and no longer targets the wrong plan.
- Privacy tweaks and the timer-resolution task are journaled and undoable.
- Registry Cleaner runs reg.exe with a hard timeout and keeps its backups in the same data folder as the journal (old backups are still found).

### Fixes
- No more flashing console window during game detection (every 3 seconds on some systems).
- Disk health verdicts are locale-independent (exit codes instead of English DISM phrases); Wi-Fi detection no longer reports every Ethernet system.
- Affinity masks work beyond 32 cores; the PC Configurator no longer re-scans on every visit and no longer recommends DDR5 for high-clocked DDR4 kits.
- Context-menu wildcards, benchmark temp files, boot-log read access, RAM counters on localized Windows, protected-process list: all corrected.
- Pending backend errors no longer leave pages spinning forever (Profiles, RegClean, Optimize, Software Installer, Debloater).
- First-run language now follows the system locale; dates follow the selected language.

## v1.6.2 — Instant update check, glowing self-update button

### Updates page
- Opening the Updates page now checks for an app update automatically: the install button appears right away, without an extra "check for updates" click.
- The app self-update actions (download/install and restart) pulse with an accent glow so the one button that updates the app itself stands out. With reduced-motion enabled a static glow is shown instead.

## v1.6.1 — Single-window admin start, scheduled task sorting

### Fixes
- Fixed the app starting twice when the UAC prompt was confirmed. The unelevated instance now decides before any window appears: "Yes" launches only the admin window, "No" only the normal one.

### Scheduled Tasks
- Tasks can now be sorted by name, creation date, and last run (click the column headers; entries without a date sort last).
- Tasks installed outside \Microsoft\ are marked and filterable as third-party, shown with their author and executable so they can be reviewed and disabled deliberately.

## v1.6.0 — Exact undo, complete localization, in-app changelog

### What's new
- The changelog now lives inside the app: a dedicated page (scroll down for older versions), a link in Settings, and a compact "What's new" bar on the home screen.
- Complete localization for all seven additional languages (Spanish, French, Portuguese, Polish, Russian, Turkish, Swedish). Any still-missing string now falls back to English instead of German.

### Reliability & honesty
- Exact undo: the RSS, USB selective-suspend and CPU core-parking tweaks now capture their real previous value instead of restoring a hardcoded guess.
- A multi-step tweak that fails now reports honestly whether the automatic rollback fully succeeded, instead of always claiming the changes were rolled back.
- Power-plan health detection uses locale-independent GUIDs, so non-English/German Windows no longer produces a false "suboptimal power plan" finding.

### Performance & UX
- Admin checks and the monitor / profile / startup / process listings no longer run on the UI thread, so the interface stays responsive.
- Pages now surface backend errors instead of hanging on a spinner, disable their buttons while an action is running (no accidental double-apply), and a Disk Analyzer scan race plus Live Monitor NaN readouts were fixed.

### Under the hood
- Sturdier registry cleaner, debloater status check and Game Boost state handling, safe environment-variable expansion, and iterative directory walks that cannot overflow the stack.

## v1.5.0 — UI/UX audit, full i18n, feature search

### What's new
- Feature search now finds individual tweaks, services, startup entries, scheduled tasks, GPU tweaks, and privacy/debloater items, then jumps straight to the matching feature.
- A Settings page centralizes language, Beginner/Expert mode, and clearing the scan cache.
- The home screen shows recently used tools for one-click return.
- Keyboard shortcuts: / focuses search and Esc clears it.

### Quality and accessibility
- Auto-Optimizer shows per-item risk and confirms before applying; destructive actions require confirmation.
- Actions report loading, success, and failures instead of silently hanging or claiming success.
- Translation coverage, keyboard focus, reduced motion, semantic headings, table headers, and narrow-window layouts were improved.

### Fixes
- Fixed a blank Optimize page caused by a shadowed translation variable.
- Fixed Debloater status refreshing after apply and Live Monitor data on first open.
- Fixed the Windows Vite watcher crash caused by the Rust target directory.

## v1.4.0 — Dashboard redesign, honest by default, restorable registry cleaner

### What's new
- New category-based dashboard home, Beginner/Expert modes, and first-run language and experience setup.
- Registry Cleaner exports the affected key before deletion and provides a Restore panel for prior cleanups.

### Fixes and honesty
- Tweaks that settle after reboot report partially applied and can be re-applied.
- Missing Windows services are treated as already satisfied instead of failing an apply operation.
- Administrator requirements, Security controls, and QoS bandwidth claims were clarified to match actual behavior.

### Under the hood
- CI now compiles the privileged Rust backend, not only the frontend.
