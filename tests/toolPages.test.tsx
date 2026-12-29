import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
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
import Cleanup from "../src/pages/Cleanup";
import DriverManager from "../src/pages/DriverManager";
import GameBooster from "../src/pages/GameBooster";
import HwMonitor from "../src/pages/HwMonitor";
import SoftwareInstaller from "../src/pages/SoftwareInstaller";
import Startup from "../src/pages/Startup";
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
  fireEvent.click(screen.getByTitle("Retry"));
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
  fireEvent.click(screen.getByTitle("Retry"));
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