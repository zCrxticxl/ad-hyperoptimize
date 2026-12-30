import React from "react";
import { readFileSync } from "node:fs";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../src/i18n", async importOriginal => ({
  ...await importOriginal<typeof import("../src/i18n")>(),
  useLang: () => ({ lang: "en", setLang: vi.fn(), t: (key: string) => key }),
}));
import { api } from "../src/api";
import Processes from "../src/pages/Processes";
import { ENTRY_IDS, levelText } from "../src/lib/processLevelText";
import { estimate, groupProcesses, preselected, resetKeys, type LevelEntry, type LevelScan, type Proc } from "../src/lib/processLevels";

const proc = (pid: number, name: string, group: string, more: Partial<Proc> = {}): Proc =>
  ({ pid, ppid: 1, name, group, cpu: 1, memMb: 100, started: String(133456789000000000n + BigInt(pid)), category: "program", close: "choice", protected: false, ...more });
const PROCS = [
  proc(10, "opera.exe", "opera", { close: "suggest" }),
  proc(11, "crash.exe", "opera", { ppid: 10, memMb: 900, close: "suggest" }),
  proc(20, "game.exe", "game"),
  proc(30, "vgc.exe", "vanguard", { close: "never", protected: true }),
  proc(40, "svchost.exe", "svchost.exe", { category: "service", close: "never", protected: true }),
];
const item = (id: string, level: number, more: Partial<LevelEntry> = {}): LevelEntry =>
  ({ id, level, state: "on", service: true, restart: true, procs: 1, memMb: 10, reason: null, ...more });
const OPERA = "startup|hkcu_run|Opera";
const makeScan = (more: Partial<LevelScan> = {}): LevelScan => ({
  now: { processes: 200, usedMb: 8000, time: 1 },
  entries: [
    item("telemetry", 1), item("maps", 1, { state: "off", procs: 0 }), item("widgets", 2, { service: false }),
    item("printing", 4, { reason: "used" }), item("devices", 4, { reason: "unknown" }), item("notifications", 4),
    item("combine_services", 4, { service: false, procs: 60, memMb: 0 }),
  ],
  starters: [
    { key: OPERA, kind: "startup", label: "Opera", enabled: true, group: "opera", advice: "suggest" },
    { key: "startup|hkcu_run|Backup", kind: "startup", label: "Backup", enabled: true, group: "backup", advice: "choice" },
    { key: "startup|hklm_run|Riot Vanguard", kind: "startup", label: "Riot Vanguard", enabled: true, group: "vanguard", advice: "never" },
  ],
  active: { level: null, keys: [] },
  revision: "rev", error: null, ...more,
});

const respond = (scan: LevelScan, answers: Record<string, unknown> = {}) =>
  invoke.mockImplementation(async (command: string) => {
    if (command in answers) {
      const a = answers[command];
      if (a instanceof Error) throw a.message;
      return typeof a === "function" ? a() : a;
    }
    if (command === "cmd_proc_list") return { coreCount: 8, processes: PROCS };
    if (command === "cmd_proclevel_scan") return scan;
    return {};
  });
const calls = (command: string) => invoke.mock.calls.filter(([c]) => c === command).map(([, args]) => args);
const open = async (name: RegExp) => {
  const button = await screen.findByRole("button", { name });
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  await screen.findByText("game.exe");
  fireEvent.click(button);
};
const checked = (name: string) => (screen.getByRole("checkbox", { name }) as HTMLInputElement).checked;
const applyButton = () => screen.getByRole("button", { name: "Apply now" }) as HTMLButtonElement;

beforeEach(() => { invoke.mockReset(); localStorage.clear(); vi.stubGlobal("confirm", vi.fn(() => true)); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it("blocks changes and offers retry when the level store is unavailable", async () => {
  respond(makeScan({ revision: null, error: "Another change is still running." }));
  render(<Processes admin />);
  const button = await screen.findByRole("button", { name: /^Gaming/ });
  expect((button as HTMLButtonElement).disabled).toBe(true);
  respond(makeScan());
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
});

it("has German and English texts for exactly the entries of the backend", () => {
  const source = readFileSync("src-tauri/src/proclevels.rs", "utf8");
  const catalog = source.slice(source.indexOf("static CATALOG"), source.indexOf("const CONTROL"));
  const ids = [...catalog.matchAll(/\be\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
  for (const id of ["edge_background", "restart_apps"]) {
    expect(catalog).toContain('e("' + id + '", 2, Kind::Tweak("' + id + '_off"))');
    for (const lang of ["en", "de"] as const) expect(levelText(lang).entry(id).loses).toBeTruthy();
  }
  expect(ids.length).toBeGreaterThan(20);
  expect([...ENTRY_IDS].sort()).toEqual(ids.sort());
  for (const lang of ["de", "en"] as const)
    for (const id of ids) expect(levelText(lang).entry(id).does).not.toBe("");
});

it("passes the exact creation time to both scheduling actions", async () => {
  respond(makeScan());
  const started = "133456789000000001";
  await api.procPriority(42, started, "Normal");
  await api.procAffinity(42, started, "3");
  expect(calls("cmd_proc_priority")).toEqual([{ pid: 42, started, priority: "Normal" }]);
  expect(calls("cmd_proc_affinity")).toEqual([{ pid: 42, started, mask: "3" }]);
});

it("excludes processes whose creation time could not be read", () => {
  expect(groupProcesses([proc(99, "test.exe", "test", { started: null })])[0].closable).toEqual([]);
});

it("groups by program and names the group after the program that started it", () => {
  const groups = groupProcesses(PROCS);
  const opera = groups.find((g) => g.key === "program|opera")!;
  expect(opera).toMatchObject({ label: "opera.exe", memMb: 1000, suggested: true });
  expect(groups.find((g) => g.label === "vgc.exe")!.closable).toEqual([]);
});

it("builds each level on the previous one and leaves used or unclear features off", () => {
  const scan = makeScan();
  expect([...preselected(scan, 1)]).toEqual(["telemetry"]);
  expect([...preselected(scan, 2)]).toEqual(["telemetry", "widgets", OPERA]);
  expect([...preselected(scan, 4)]).toEqual(["telemetry", "widgets", "notifications", "combine_services", OPERA]);
  expect([...preselected(scan, 5)]).toEqual([]);
  expect([...preselected(scan, 5, ["printing", "gone"])]).toEqual(["printing"]);
});

it("does not count services twice when the rest is combined", () => {
  const scan = makeScan();
  expect(estimate(scan, new Set(["combine_services"]), []).processes).toBe(140);
  expect(estimate(scan, new Set(["combine_services", "telemetry"]), []).processes).toBe(140);
  expect(estimate(scan, new Set(["telemetry"]), groupProcesses(PROCS)).processes).toBe(196);
});

it("shows a failed downgrade as partial and keeps undo available", async () => {
  respond(makeScan({ active: { level: null, partialLevel: 1, keys: ["notifications"] } }));
  render(<Processes admin />);
  expect(await screen.findByText("Remove bloat was only partly applied.")).toBeTruthy();
  expect(screen.queryByText("Active")).toBeNull();
  expect(screen.getByRole("button", { name: "Undo everything" })).toBeTruthy();
  expect(levelText("de").x("partialTitle", { level: "Bloat weg" })).toBe("Bloat weg wurde nur teilweise angewendet.");
});

it("excludes vanished starters from the reset preview while keeping them available for undo", () => {
  const scan = makeScan({ active: { level: 4, keys: [OPERA, "startup|hkcu_run|Gone", "printing"] } });
  expect(resetKeys(scan, new Set())).toEqual([OPERA, "printing"]);
  expect(scan.active.keys).toContain("startup|hkcu_run|Gone");
});

it("only turns back on what was changed here", () => {
  const scan = makeScan({ active: { level: 4, keys: ["notifications", "telemetry"] } });
  expect(resetKeys(scan, new Set(["telemetry"]))).toEqual(["notifications"]);
});

it("shows what stops working before Ultra and changes nothing without confirmation", async () => {
  respond(makeScan(), {
    cmd_create_restore_point: "ok",
    cmd_proclevel_apply: { results: [{ key: "telemetry", status: "changed" }, { key: "widgets", status: "failed", error: "Still needed by: Foo" }] },
    cmd_proc_close: { results: [{ pid: 10, name: "opera.exe", status: "closed" }, { pid: 11, status: "closed" }] },
  });
  render(<Processes admin />);
  await open(/Ultra Performance/);
  expect(screen.getByText("Nothing has been changed yet.")).toBeTruthy();
  expect(screen.getByText(/You no longer get Windows notifications/)).toBeTruthy();
  expect(screen.getByText(/Restart needed: yes/)).toBeTruthy();
  expect(screen.getByText(/unsaved work can be lost/)).toBeTruthy();
  expect(screen.getByText(/In use on this PC/)).toBeTruthy();
  expect(checked("Printing")).toBe(false);
  expect(checked("opera.exe")).toBe(true);
  expect(checked("game.exe")).toBe(false);
  expect(screen.queryByRole("checkbox", { name: "Riot Vanguard" })).toBeNull();
  expect(applyButton().disabled).toBe(true);
  fireEvent.click(screen.getByRole("checkbox", { name: "Notifications" }));
  expect(screen.queryByText(/You no longer get Windows notifications/)).toBeNull();
  const summary = within(applyButton().closest(".level-summary") as HTMLElement);
  expect(summary.getByText("levelChanges").textContent).toBe("levelChanges 4");
  expect(summary.getByText("levelClose").textContent).toBe("levelClose 1");
  expect(calls("cmd_proclevel_apply")).toEqual([]);

  fireEvent.click(screen.getByRole("checkbox", { name: /I have read/ }));
  fireEvent.click(applyButton());
  expect(await screen.findByText(/Still needed by: Foo/)).toBeTruthy();
  expect(calls("cmd_proclevel_apply")).toEqual([{ level: 4, keys: ["telemetry", "widgets", "combine_services", OPERA], replace: true, revision: "rev" }]);
  expect(calls("cmd_proc_close")).toEqual([{ targets: [{ pid: 10, started: "133456789000000010" }, { pid: 11, started: "133456789000000011" }], force: false }]);
  const order = invoke.mock.calls.map(([c]) => c);
  expect(order.indexOf("cmd_create_restore_point")).toBeLessThan(order.indexOf("cmd_proclevel_apply"));
});

it("stops when the restore point fails", async () => {
  respond(makeScan(), { cmd_create_restore_point: new Error("protection off") });
  render(<Processes admin />);
  await open(/Ultra Performance/);
  fireEvent.click(screen.getByRole("checkbox", { name: /I have read/ }));
  fireEvent.click(applyButton());
  expect(await screen.findByText(/protection off/)).toBeTruthy();
  expect(calls("cmd_proclevel_apply")).toEqual([]);
  expect(calls("cmd_proc_close")).toEqual([]);
});

it("keeps the result of the settings when closing programs fails", async () => {
  respond(makeScan(), {
    cmd_proclevel_apply: { results: [{ key: "telemetry", status: "changed" }] },
    cmd_proc_close: new Error("close broke"),
  });
  render(<Processes admin />);
  await open(/^Gaming/);
  fireEvent.click(applyButton());
  expect(await screen.findByText("Result")).toBeTruthy();
  expect(screen.getByText("changed")).toBeTruthy();
  expect(screen.getByText(/close broke/)).toBeTruthy();
  expect(screen.getByRole("status").classList.contains("warn-banner")).toBe(true);
});

it("announces what a lower level turns back on", async () => {
  respond(makeScan({ active: { level: 4, keys: ["notifications", "telemetry"], restartPending: true, baseline: sample } }),
    { cmd_proclevel_apply: { results: [{ key: "notifications", status: "restored" }] } });
  render(<Processes admin />);
  await open(/^Remove bloat/);
  expect(screen.getByText(/5 processes now/)).toBeTruthy();
  expect(screen.getByText(/Restart your PC before measuring/)).toBeTruthy();
  expect(screen.queryByText(/260/)).toBeNull();
  expect(screen.queryByText("Measure now")).toBeNull();
  expect(screen.getByTestId("estimate").textContent).toBe("More processes than now");
  const heading = screen.getByText("This is turned back on");
  expect(within(heading.parentElement!).getByText("Notifications")).toBeTruthy();
  fireEvent.click(applyButton());
  expect(await screen.findByText("restored")).toBeTruthy();
  expect(calls("cmd_proclevel_apply")).toEqual([{ level: 1, keys: ["telemetry"], replace: true, revision: "rev" }]);
});

it("undoes everything and names entries that were changed elsewhere", async () => {
  respond(makeScan({ active: { level: 1, keys: ["telemetry"] } }),
    { cmd_proclevel_undo: { results: [{ key: "telemetry", status: "failed", error: "conflict" }] } });
  render(<Processes admin />);
  fireEvent.click(await screen.findByRole("button", { name: "Undo everything" }));
  expect(await screen.findByText(/was changed again later/)).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Result" }));
  expect(screen.getByText("Not everything could be restored:")).toBeTruthy();
  expect(calls("cmd_proclevel_undo")).toEqual([{ keys: null }]);
});

it.each(["row", "preview"])("pins the %s targets through refresh and PID reuse", async (where) => {
  let processes = PROCS;
  respond(makeScan(), {
    cmd_proc_list: () => ({ coreCount: 8, processes }),
    cmd_proclevel_apply: { results: [] },
    cmd_proc_close: { results: [] },
  });
  render(<Processes admin />);
  const row = (await screen.findByText("opera.exe")).closest("tr")!;
  if (where === "preview") await open(/^Gaming/);
  else fireEvent.click(within(row).getByRole("button", { name: "procKill" }));
  processes = [...PROCS.map(p => p.pid === 10 ? { ...p, started: "replacement" } : p), proc(12, "opera.exe", "opera")];
  fireEvent.click(screen.getByRole("button", { name: "procRefresh" }));
  await within(row).findByText("1100 MB");
  if (where === "preview") {
    await waitFor(() => expect(applyButton().disabled).toBe(false));
    fireEvent.click(applyButton());
  } else fireEvent.click(within(row).getByRole("button", { name: "confirm" }));
  await waitFor(() => expect(calls("cmd_proc_close")).toEqual([{
    targets: PROCS.slice(0, 2).map(({ pid, started }) => ({ pid, started })), force: false,
  }]));
});

it("keeps explicit undo available while inventory errors block level changes", async () => {
  respond(makeScan({ error: "tasks unavailable", revision: null, canUndo: true, active: { level: 4, keys: ["notifications"] } }));
  render(<Processes admin mode="beginner" />);
  expect((await screen.findByRole("button", { name: /^Balanced/ })) as HTMLButtonElement).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "Undo everything" })).toHaveProperty("disabled", false);
});

it("requires Expert mode for advanced previews and dismisses them on downgrade", async () => {
  respond(makeScan({ active: { level: 4, keys: ["notifications"] } }));
  const request = vi.fn(() => false);
  const view = render(<Processes admin mode="beginner" requestExpert={request} />);
  await open(/^Balanced/);
  expect(applyButton()).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "cancel" }));
  for (const name of [/^Gaming/, /^Ultra Performance/, /^Own selection/]) await open(name);
  expect(request).toHaveBeenCalledTimes(3);
  expect(screen.queryByText("Apply now")).toBeNull();
  expect(screen.getByRole("button", { name: "Undo everything" })).toBeTruthy();
  view.rerender(<Processes admin mode="expert" />);
  await open(/^Gaming/);
  expect(applyButton()).toBeTruthy();
  view.rerender(<Processes admin mode="beginner" />);
  expect(screen.queryByText("Apply now")).toBeNull();
});

it("identifies saved choices alongside current usage warnings", async () => {
  localStorage.setItem("processLevels.custom", JSON.stringify(["printing", "devices"]));
  respond(makeScan());
  render(<Processes admin />);
  await open(/^Own selection/);
  expect(checked("Printing")).toBe(true);
  expect(screen.getAllByText(/procSavedChoice/)).toHaveLength(2);
  expect(screen.queryByText(/not preselected/)).toBeNull();
});

it("asks a program to close first and forces it only after a second click", async () => {
  let force = false;
  respond(makeScan(), { cmd_proc_close: () => {
    const status = force ? "closed" : "running"; force = true;
    return { results: [{ pid: 20, name: "game.exe", status }] };
  } });
  render(<Processes admin />);
  const row = (await screen.findByText("game.exe")).closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: "procKill" }));
  expect(calls("cmd_proc_close")).toEqual([]);
  fireEvent.click(within(row).getByRole("button", { name: "confirm" }));
  fireEvent.click(await screen.findByRole("button", { name: "Force to close" }));
  const targets = [{ pid: 20, started: "133456789000000020" }];
  await waitFor(() => expect(calls("cmd_proc_close")).toEqual([{ targets, force: false }, { targets, force: true }]));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Force to close" })).toBeNull());
});

it("offers no ending for protected processes and separates the autostart", async () => {
  respond(makeScan(), { cmd_proclevel_apply: { results: [{ key: OPERA, status: "changed" }] } });
  render(<Processes admin />);
  const guard = (await screen.findByText("vgc.exe")).closest("tr")!;
  expect(within(guard).queryByRole("button", { name: "procKill" })).toBeNull();
  expect(within(guard).queryByRole("button", { name: "No longer start automatically" })).toBeNull();
  fireEvent.click(await screen.findByRole("button", { name: "No longer start automatically" }));
  await waitFor(() => expect(calls("cmd_proclevel_apply")).toEqual([{ level: 5, keys: [OPERA], replace: false }]));
  expect(calls("cmd_proc_close")).toEqual([]);
});

it("changes nothing without administrator rights", async () => {
  respond(makeScan());
  render(<Processes />);
  await open(/^Balanced/);
  expect(applyButton().disabled).toBe(true);
  expect(screen.getByText(/Restart the app as administrator/)).toBeTruthy();
});

const sample = { processes: 260, svchost: 80, usedMb: 8000, cpu: 3.2, uptime: 7200, programs: ["game.exe"] };

it("adds known savings back without counting service hosts twice in either direction", () => {
  const savings = {
    telemetry: { procs: 2, memMb: 30, service: true },
    combine_services: { procs: 60, memMb: 0, service: false },
  };
  const scan = makeScan({ active: { level: 4, keys: Object.keys(savings), savings } });
  scan.entries.forEach(e => { e.state = "off"; });
  expect(estimate(scan, new Set(), [])).toEqual({ processes: 260, usedMb: 8030 });
  expect(estimate(scan, new Set(["telemetry"]), []).processes).toBe(258);
  expect(estimate(scan, new Set(["combine_services"]), [])).toEqual({ processes: 200, usedMb: 8030 });
  scan.active.keys = ["telemetry"];
  expect(estimate(scan, new Set(), [])).toEqual({ processes: 202, usedMb: 8030 });
  delete scan.active.savings;
  expect(estimate(scan, new Set(), [])).toEqual({ processes: null, usedMb: null });
});

it("excludes the app tree from CPU even in a mixed group", () => {
  const [group] = groupProcesses([PROCS[0], { ...PROCS[1], own: true, cpu: 27 }]);
  expect(group.cpu).toBe(1);
  expect(group.procs).toHaveLength(2);
});

it("leaves blocked Widgets unchecked even for a saved selection", async () => {
  const scan = makeScan({ entries: [item("widgets", 2, { reason: "blocked" })] });
  expect(preselected(scan, 5, ["widgets"]).has("widgets")).toBe(false);
  respond(scan);
  render(<Processes admin />);
  await open(/^Balanced/);
  expect(checked(levelText("en").entry("widgets").name)).toBe(false);
  expect(screen.getByText(/UCPD.*Taskbar/)).toBeTruthy();
});

it("offers a post-boot measurement and flags different workloads and uptimes", async () => {
  const result = { ...sample, processes: 159, uptime: 120, programs: ["editor.exe"] };
  respond(makeScan({ active: { level: 4, keys: ["telemetry"], baseline: sample, result, uptime: 130 } }));
  render(<Processes admin />);
  expect(await screen.findByText(/Windows is still starting/)).toBeTruthy();
  expect(screen.getByText("-101")).toBeTruthy();
  expect(screen.getByText(/Open only before.*game.exe/)).toBeTruthy();
  expect(screen.getByText(/Open only after.*editor.exe/)).toBeTruthy();
  expect(screen.getByText(/Uptime differs greatly/)).toBeTruthy();
  fireEvent.click(screen.getByText("Measure now"));
  await waitFor(() => expect(calls("cmd_proclevel_measure")).toHaveLength(1));
});

it("does not add an already running service back before reboot", () => {
  const scan = makeScan({
    entries: [item("telemetry", 1, { state: "off", running: true })],
    active: { level: 1, keys: ["telemetry"], pendingKeys: ["telemetry"],
      savings: { telemetry: { procs: 1, memMb: 10, service: true } } },
  });
  expect(estimate(scan, new Set(), [])).toEqual({ processes: 200, usedMb: 8000 });
  expect(estimate(scan, new Set(["telemetry"]), [])).toEqual({ processes: 199, usedMb: 7990 });
});

it("can skip sampling without canceling the confirmed level", async () => {
  let finish!: (value: unknown) => void;
  const applied = new Promise(resolve => { finish = resolve; });
  const scan = makeScan();
  respond(scan, { cmd_proclevel_apply: () => applied, cmd_proclevel_progress: 4 });
  render(<Processes admin />);
  await open(/^Remove bloat/);
  fireEvent.click(applyButton());
  fireEvent.click(await screen.findByText("Skip measurement", {}, { timeout: 3000 }));
  expect(calls("cmd_proclevel_progress")).toContainEqual({ skip: true });
  scan.active = { level: 1, keys: ["telemetry"], restartPending: true };
  scan.entries[0] = item("telemetry", 1, { state: "off", running: true });
  finish({ results: [{ key: "telemetry", status: "changed" }] });
  expect(await screen.findByText("changed, takes effect after restart")).toBeTruthy();
  expect(screen.queryByText(/before, .*now/)).toBeNull();
  expect(calls("cmd_proclevel_apply")).toHaveLength(1);
});

it("focuses the summary and separates failed and partial changes before successes", async () => {
  respond(makeScan(), { cmd_proclevel_apply: { results: [
    { key: "widgets", status: "changed" }, { key: "maps", status: "already" },
    { key: "printing", status: "failed", partial: true, error: "some" },
    { key: "telemetry", status: "failed", error: "all" },
  ] } });
  render(<Processes admin />);
  await open(/^Balanced/);
  fireEvent.click(applyButton());
  const title = await screen.findByRole("heading", { name: "Result" });
  expect(document.activeElement).toBe(title);
  const card = within(title.parentElement!);
  const summary = card.getByRole("status");
  expect(summary.classList.contains("warn-banner")).toBe(true);
  expect(summary.textContent?.match(/\d+/g)).toEqual(["1", "1", "1", "1"]);
  expect(summary.textContent).toContain(levelText("en").x("undoAll"));
  const rows = card.getAllByRole("listitem");
  expect(rows[0].textContent).toContain("all");
  expect(rows[1].textContent).toContain(levelText("en").x("stPartial"));
});

it("updates the preview and requires fresh confirmation for custom Ultra entries", async () => {
  respond(makeScan(), { cmd_proclevel_apply: { results: [] } });
  render(<Processes admin />);
  await open(/^Own selection/);
  const printing = screen.getByRole("checkbox", { name: "Printing" });
  const caption = () => printing.closest("label")!.textContent;
  const before = caption();
  expect(before).not.toContain(levelText("en").entry("printing").does);
  fireEvent.click(printing);
  expect(caption()).toContain(levelText("en").entry("printing").does);
  expect(applyButton().disabled).toBe(true);
  const confirm = () => screen.getByRole("checkbox", { name: /I have read/ });
  fireEvent.click(confirm());
  expect(applyButton().disabled).toBe(false);
  fireEvent.click(printing);
  expect(caption()).toBe(before);
  expect(screen.queryByRole("checkbox", { name: /I have read/ })).toBeNull();
  fireEvent.click(screen.getByRole("checkbox", { name: "Combine Windows services" }));
  expect(applyButton().disabled).toBe(true);
  fireEvent.click(confirm());
  fireEvent.click(applyButton());
  await screen.findByText("Result");
  const commands = invoke.mock.calls.map(([c]) => c);
  expect(calls("cmd_create_restore_point")).toHaveLength(1);
  expect(commands.indexOf("cmd_create_restore_point")).toBeLessThan(commands.indexOf("cmd_proclevel_apply"));
});

it("distinguishes keeping a feature off from restoring it", async () => {
  respond(makeScan({ active: { level: 1, keys: ["maps"] } }));
  render(<Processes admin />);
  await open(/^Own selection/);
  const maps = screen.getByRole("checkbox", { name: "Offline maps" });
  const { x } = levelText("en");
  expect(maps.closest("label")!.textContent).toContain(x("stays", { state: x("off") }));
  fireEvent.click(maps);
  expect(maps.closest("label")!.textContent).toContain(x("restoreState"));
});

it("retries measurement beside the original control", async () => {
  respond(makeScan({ active: { level: 1, keys: ["telemetry"], baseline: sample } }),
    { cmd_proclevel_measure: new Error("sampling failed") });
  render(<Processes admin />);
  const button = await screen.findByText("Measure now");
  fireEvent.click(button);
  const alert = await within(button.parentElement!).findByRole("alert");
  fireEvent.click(within(alert).getByRole("button"));
  await waitFor(() => expect(calls("cmd_proclevel_measure")).toHaveLength(2));
});

it("resets a process search with no hits", async () => {
  respond(makeScan());
  render(<Processes admin />);
  await screen.findByText("game.exe");
  const search = screen.getByLabelText("procFilter") as HTMLInputElement;
  fireEvent.change(search, { target: { value: "nonexistent" } });
  expect(screen.queryByText("game.exe")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: levelText("en").x("clearFilters") }));
  expect(search.value).toBe("");
  expect(screen.getByText("game.exe")).toBeTruthy();
});
