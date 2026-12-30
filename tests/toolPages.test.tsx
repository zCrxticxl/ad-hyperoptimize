import React from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => vi.fn()) }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: vi.fn(async () => null) }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: vi.fn() }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "1.0.0") }));
vi.mock("../src/i18n", async importOriginal => ({
  ...await importOriginal<typeof import("../src/i18n")>(),
  useLang: () => ({ lang: "en", setLang: vi.fn(), t: (key: string) => key }),
}));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null }));
import AppUninstaller from "../src/pages/AppUninstaller";
import RegClean from "../src/pages/RegClean";
import RestorePointManager from "../src/pages/RestorePointManager";
import Cleanup from "../src/pages/Cleanup";
import DriverManager from "../src/pages/DriverManager";
import GameBooster from "../src/pages/GameBooster";
import HwMonitor from "../src/pages/HwMonitor";
import SoftwareInstaller from "../src/pages/SoftwareInstaller";
import Startup from "../src/pages/Startup";
import { check } from "@tauri-apps/plugin-updater";
import Updates from "../src/pages/Updates";

const respond = (answers: Record<string, unknown>) =>
  invoke.mockImplementation(async (command: string) => command in answers ? answers[command] : {});
const calls = (command: string) => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);

beforeEach(() => { invoke.mockReset(); vi.stubGlobal("confirm", vi.fn(() => true)); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it("sends apps installed for one account to Windows instead of starting them elevated", async () => {
  respond({ cmd_uninstaller_list: { apps: [
    { name: "Discord", hive: "HKCU", uninstallKey: "a", uninstallString: "x.exe" },
    { name: "7-Zip", hive: "HKLM", uninstallKey: "b", uninstallString: "y.exe" },
  ] } });
  render(<AppUninstaller admin />);
  fireEvent.click(await screen.findByRole("button", { name: /uninstInWindows/ }));
  expect(await screen.findByText("uninstWindowsHint")).toBeTruthy();
  expect(calls("cmd_open_windows_settings")).toEqual([{ page: "appsfeatures" }]);
  expect(calls("cmd_uninstall_app")).toEqual([]);
  expect(screen.getAllByRole("button", { name: "uninstUninstallBtn" })).toHaveLength(1);
});

it("installs only the selected driver updates", async () => {
  const id = (n: number) => `381b4222-f694-41f0-9685-ff5bb260df2${n}`;
  respond({
    cmd_scan_app_updates: { apps: [], count: 0 },
    cmd_scan_driver_updates: { count: 2, drivers: [{ id: id(1), title: "Audio" }, { id: id(2), title: "LAN" }] },
    cmd_install_driver_updates: { installed: 1, overall: "Succeeded", results: [{ title: "LAN", result: "Succeeded" }] },
  });
  render(<Updates admin />);
  fireEvent.click(await screen.findByRole("button", { name: "updatesCheckDrivers" }));
  const start = await screen.findByRole("button", { name: /updatesDriverInstallBtn/ }) as HTMLButtonElement;
  expect(start.disabled).toBe(true);
  fireEvent.click(screen.getByRole("checkbox", { name: "LAN" }));
  fireEvent.click(start);
  fireEvent.click(await screen.findByRole("button", { name: "install" }));
  await waitFor(() => expect(calls("cmd_install_driver_updates")).toEqual([{ ids: [id(2)] }]));
});

it("opens the official page for apps winget does not offer", async () => {
  respond({
    cmd_sw_catalog: [
      { id: "7zip", name: "7-Zip", category: "utilities", desc: "", wingetId: "7zip.7zip", icon: "", recommended: true },
      { id: "xbox", name: "Xbox App", category: "gaming", desc: "", url: "https://www.xbox.com/x", icon: "", recommended: true },
    ],
    cmd_sw_check_installed: {},
  });
  render(<SoftwareInstaller admin />);
  fireEvent.click(await screen.findByRole("button", { name: /softinstOpenPage/ }));
  expect(calls("cmd_open_path")).toEqual([{ path: "https://www.xbox.com/x" }]);
  fireEvent.click(screen.getByRole("button", { name: /softinstRecommended/ }));
  fireEvent.click(screen.getByRole("button", { name: /softinstInstallBtn \(1\)/ }));
  await waitFor(() => expect(calls("cmd_sw_install")).toEqual([{ wingetIds: ["7zip.7zip"] }]));
});

it("never preselects the recycle bin and warns before emptying it", async () => {
  respond({ cmd_scan_cleanup: { time: new Date().toISOString(), data: [
    { id: "recycle_bin", name: "Recycle Bin", note: "", fileCount: 3, bytes: 5000 },
  ] }, cmd_run_cleanup: { freedBytes: 0, deleted: 0, skippedInUse: 0, errors: ["Recycle Bin: 0x80070005"] } });
  render(<Cleanup admin />);
  const box = await screen.findByRole("checkbox", { name: "Recycle Bin" }) as HTMLInputElement;
  expect(box.checked).toBe(false);
  fireEvent.click(box);
  fireEvent.click(screen.getByRole("button", { name: /cleanupCleanSelected/ }));
  expect(screen.getByText(/cleanupRecycleConfirm/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "cleanupConfirmDelete" }));
  expect(await screen.findByText(/0x80070005/)).toBeTruthy();
});

it("keeps startup totals unknown after read errors and retries the list", async () => {
  respond({ cmd_startup_list: { items: [], errors: [] } });
  invoke.mockResolvedValueOnce({ items: [], errors: ["unreadable"] });
  render(<Startup admin />);
  await screen.findByRole("alert");
  expect(screen.queryByText("startupEmpty")).toBeNull();
  expect(screen.getByText(/startupEntries/).textContent).not.toContain("0");
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await screen.findByText("startupEmpty");
  expect(calls("cmd_startup_list")).toHaveLength(2);
});

it("shows Store app names in the startup list and switches the exact task", async () => {
  const name = "App_abc/Start";
  respond({ cmd_startup_list: { items: [{ scope: "store_startup_task", name, label: "Apple Devices", command: "Start", enabled: true }], errors: [] } });
  render(<Startup admin />);
  fireEvent.click(await screen.findByRole("switch", { name: "Apple Devices" }));
  await waitFor(() => expect(calls("cmd_startup_toggle")).toEqual([{ scope: "store_startup_task", name, enable: false }]));
});

it("reports failed queries instead of an empty list and can retry", async () => {
  respond({ cmd_drivers_list: { drivers: [], error: "WMI down" } });
  const drivers = render(<DriverManager admin />);
  expect(await screen.findByText(/WMI down/)).toBeTruthy();
  expect(screen.queryByText("drvNoMatch")).toBeNull();
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await waitFor(() => expect(calls("cmd_drivers_list")).toHaveLength(2));
  drivers.unmount();

  respond({ cmd_hw_full: { temps: { gpus: [{ name: "AMD Radeon", vendor: "AMD", tempC: 48, powerPct: 10, fanRpm: 900 }] }, smart: { disks: [], error: "storage down" }, fans: { fans: [] } } });
  const hw = render(<HwMonitor />);
  expect(await screen.findByText(/storage down/)).toBeTruthy();
  expect(screen.queryByText("hwmonNoDiskData")).toBeNull();
  expect(screen.getByText("900 RPM")).toBeTruthy();
  hw.unmount();

  respond({ cmd_gameboost_running_games: { games: [], error: "query down" }, cmd_gameboost_background_procs: { procs: [] }, cmd_gameboost_get_status: {} });
  render(<GameBooster admin />);
  expect(await screen.findByText(/query down/)).toBeTruthy();
  expect(screen.queryByText("gameboostNoHeavyProcs")).toBeNull();
});
it("ignores older cleanup results and invalidates confirmation on edits and rescan", async () => {
  const result = (name: string) => ({ time: new Date().toISOString(), data: [
    { id: "temp", name, note: "", fileCount: 1, bytes: 42 },
  ] });
  let finish!: (value: unknown) => void;
  invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
    .mockResolvedValue(result("Temp"));
  render(<React.StrictMode><Cleanup admin /></React.StrictMode>);
  const box = await screen.findByRole("checkbox", { name: "Temp" });
  const start = () => fireEvent.click(screen.getByRole("button", { name: /cleanupCleanSelected/ }));
  fireEvent.click(box);
  start();
  await act(async () => finish(result("Stale")));
  expect(screen.queryByText("Stale")).toBeNull();
  expect(screen.getByText("cleanupConfirmDelete")).toBeTruthy();
  fireEvent.click(box);
  expect(screen.queryByText("cleanupConfirmDelete")).toBeNull();
  fireEvent.click(box);
  start();
  fireEvent.click(screen.getByText("cleanupRescan"));
  await screen.findByRole("checkbox", { name: "Temp" });
  expect(screen.queryByText("cleanupConfirmDelete")).toBeNull();
  expect(screen.getByRole("button", { name: /cleanupCleanSelected/ })).toHaveProperty("disabled", true);
  expect(calls("cmd_run_cleanup")).toEqual([]);
});

it("offers retry instead of a zero total after a failed cleanup scan", async () => {
  invoke.mockRejectedValueOnce("Access denied").mockResolvedValue({ time: new Date().toISOString(), data: [] });
  render(<Cleanup admin />);
  await screen.findByRole("alert");
  expect(screen.queryByText(/cleanupReclaimable/)).toBeNull();
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await screen.findByText(/cleanupReclaimable/);
  expect(calls("cmd_scan_cleanup")).toEqual([{ force: false }, { force: true }]);
});

it("previews the complete registry payload even when the search hides selected entries", async () => {
  const entries = ["Alpha", "Beta"].map(id => ({
    id, displayName: id, root: "HKCU", keyPath: "Software\\" + id, category: "Other",
    badPath: id, valueName: "Value", relatedValues: [], reason: "",
  }));
  respond({ cmd_regclean_scan: { orphans: entries, total: 2, counts: { Other: 2 } } });
  render(<RegClean admin />);
  fireEvent.click(await screen.findByText("selectAll"));
  fireEvent.click(screen.getByText(/regBackupPrefix/));
  fireEvent.click(screen.getAllByRole("checkbox")[1]);
  expect(screen.queryByText("regConfirmBtn")).toBeNull();
  fireEvent.click(screen.getByText("selectAll"));
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Alpha" } });
  fireEvent.click(screen.getByText(/regBackupPrefix/));
  expect(screen.getByText(/regHidden: 1/)).toBeTruthy();
  const preview = screen.getAllByRole("listitem");
  expect(preview).toHaveLength(2);
  entries.forEach((entry, i) => expect(preview[i].textContent).toContain(entry.keyPath));
  fireEvent.click(screen.getByText("regConfirmBtn"));
  await waitFor(() => expect(calls("cmd_regclean_clean")).toEqual([{ entries }]));
});

it("keeps same-name leftovers tied to their uninstall keys and excludes name-only matches", async () => {
  let apps = ["A", "B"].map(key => ({
    name: "Example", publisher: key, uninstallKey: key, hive: "HKLM", uninstallString: "same.exe",
    installLocation: "C:\\" + key + "\\Example",
  }));
  const [a, b] = apps;
  invoke.mockImplementation(async (command, args) => {
    if (command === "cmd_uninstaller_list") return { apps };
    if (command === "cmd_uninstall_app") { apps = apps.slice(1); return "Done"; }
    if (command === "cmd_scan_leftovers") return { leftovers: [
      { type: "folder", path: args.installLocation }, { type: "registry", path: "HKCU:\\Software\\Example" },
    ] };
    return "Cleaned";
  });
  render(<AppUninstaller admin />);
  fireEvent.click((await screen.findAllByText("uninstUninstallBtn"))[0]);
  await screen.findByText(/uninstScanLeftovers/);
  fireEvent.click(screen.getByText("uninstUninstallBtn"));
  await waitFor(() => expect(screen.getAllByText(/uninstScanLeftovers/)).toHaveLength(2));
  fireEvent.click(screen.getAllByText(/uninstScanLeftovers/)[0]);
  await screen.findByText(a.installLocation);
  fireEvent.click(screen.getByRole("checkbox"));
  fireEvent.click(screen.getAllByText(/uninstScanLeftovers/)[1]);
  await screen.findByText(b.installLocation);
  expect(screen.getAllByRole("checkbox").map(box => (box as HTMLInputElement).checked)).toEqual([true, false]);
  expect(calls("cmd_scan_leftovers")).toEqual([a, b].map(app => ({
    appName: app.name, publisher: app.publisher, installLocation: app.installLocation,
  })));
  fireEvent.click(screen.getByText(/uninstClean \(1\)/));
  fireEvent.click(screen.getByText("uninstConfirmCleanBtn"));
  await screen.findByText("Cleaned");
  expect(calls("cmd_clean_leftovers")).toEqual([{ paths: [a.installLocation] }]);
  expect(screen.getByText(b.installLocation)).toBeTruthy();
});

it("keeps restore action feedback when the subsequent list refresh fails", async () => {
  invoke.mockResolvedValueOnce(null).mockResolvedValueOnce("Created").mockResolvedValueOnce({ error: "Access denied" });
  render(<RestorePointManager admin />);
  await screen.findByText("restoreEmpty");
  fireEvent.click(screen.getByText(/restoreCreateBtn/));
  await screen.findByRole("alert");
  expect(screen.queryByText("restoreEmpty")).toBeNull();
  expect(screen.getByText("Created")).toBeTruthy();
});

it("retries a failed app update scan without leaving the old error", async () => {
  let failed = false;
  invoke.mockImplementation(async (command: string) => {
    if (command !== "cmd_scan_app_updates") return {};
    if (!failed) { failed = true; throw "winget failed"; }
    return { apps: [], count: 0 };
  });
  render(<Updates admin />);
  const alert = await screen.findByRole("alert");
  expect(screen.queryByText("updatesAllCurrent")).toBeNull();
  fireEvent.click(within(alert).getByRole("button", { name: "retryCheck" }));
  expect(await screen.findByText("updatesAllCurrent")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("reports an unreachable update server without claiming the version is current", async () => {
  respond({ cmd_scan_app_updates: { apps: [], count: 0 } });
  vi.mocked(check).mockRejectedValueOnce(new Error("network unreachable"));
  render(<Updates admin />);
  expect(await screen.findByText(/updCheckFailed/)).toBeTruthy();
  expect(screen.queryByText(/updUpToDate|latest available build/)).toBeNull();
});
