import React from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const { invoke, unlisten, checkUpdate } = vi.hoisted(() => ({ invoke: vi.fn(), unlisten: vi.fn(), checkUpdate: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => unlisten) }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: checkUpdate }));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: vi.fn(async () => "1.7.0") }));
vi.mock("../src/i18n", async importOriginal => ({
  ...await importOriginal<typeof import("../src/i18n")>(),
  useLang: () => ({ lang: "de", setLang: vi.fn(), t: (key: string) => key }),
}));
vi.mock("../src/pages/Dashboard", () => ({ default: ({ go }: { go: (id: string) => void }) =>
  <><div>dashboard-body</div><button onClick={() => go("latency")}>internal link</button></> }));
vi.mock("../src/components/FpsMeasure", () => ({ FpsMeasure: () => null }));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null }));
vi.mock("recharts", async importOriginal => ({
  ...await importOriginal<typeof import("recharts")>(),
  ResponsiveContainer: () => null,
}));
import App, { buildNav } from "../src/App";
import { tutorialSteps } from "../src/components/Tutorial";
import HwMonitor from "../src/pages/HwMonitor";
import Monitor from "../src/pages/Monitor";
import { api } from "../src/api";
import { pendingOperations } from "../src/lib/pendingOperations";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

beforeEach(() => {
  localStorage.removeItem("ui.tutorial.v1");
  localStorage.setItem("ui.onboarded", "1");
  localStorage.setItem("ui.mode", "expert");
  Element.prototype.scrollIntoView = vi.fn();
  vi.stubGlobal("CSS", { escape: (s: string) => s.replace(/["\\]/g, "\\$&") });
  checkUpdate.mockReset().mockResolvedValue(null);
  invoke.mockReset();
  unlisten.mockReset();
  let recording = false;
  invoke.mockImplementation(async (command: string) => {
    if (command === "cmd_is_admin") return true;
    if (command === "cmd_broker_status") return { available: false, connected: false };
    if (command === "cmd_wpr_status") return recording;
    if (command === "cmd_wpr_start") { recording = true; return "recording"; }
    if (command === "cmd_proc_list") return { processes: [{ pid: 42, started: "133456789000000001", name: "game.exe", cpu: 1, memMb: 20 }] };
    if (command === "cmd_startup_list") return { items: [
      { scope: "copilot_startup_task", name: "Microsoft Copilot", command: "copilotapp_proxy.exe", enabled: true },
      { scope: "hkcu_run", name: "Discord", enabled: true },
      { scope: "hklm_run", name: "Discord", enabled: true },
    ] };
    if (command === "cmd_schedtasks_list") return { tasks: [
      { path: "\\One\\", name: "Backup", enabled: true, isBloat: false, origin: "thirdparty" },
      { path: "\\Two\\", name: "Backup", enabled: true, isBloat: false, origin: "thirdparty" },
    ] };
    if (["cmd_gpu_scan", "cmd_privacy_scan", "cmd_debloater_tweaks_list"].includes(command)) return { tweaks: [] };
    if (command === "cmd_services_list") return { services: [] };
    return [];
  });
});
afterEach(() => { cleanup(); vi.useRealTimers(); expect(pendingOperations.getSnapshot()).toBe(0); });

async function openBenchmark() {
  render(<App />);
  fireEvent.change(screen.getByRole("textbox", { name: "navSearchTools" }), { target: { value: "benchmark" } });
  fireEvent.click(await screen.findByRole("button", { name: /navBenchmark/ }));
  await screen.findByText("benchTitle");
}

describe("navigation with the real API tracker and mocked Tauri", () => {
  it("selects both levels for a direct link and resets the scroll position", async () => {
    render(<App />);
    const main = screen.getByRole("main");
    main.scrollTop = 350;
    fireEvent.click(screen.getByText("navPowerPlan", { selector: ".tool-card b" }));
    expect(main.scrollTop).toBe(0);
    expect(screen.getByRole("tab", { name: "tabAll", selected: true })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "navPowerPlan", selected: true })).toBeTruthy();
    expect(screen.getAllByRole("tab")).toHaveLength(8);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_powerplan_list", undefined));
  });

  it("moves focus and selection together, including wraparound, Home and End", async () => {
    render(<App />);
    fireEvent.click(screen.getByText("navPowerPlan", { selector: ".tool-card b" }));
    const move = (key: string, label: string) => {
      fireEvent.keyDown(screen.getByRole("tab", { name: /navPowerPlan|navOptimize/, selected: true }), { key });
      const selected = screen.getByRole("tab", { name: label, selected: true });
      expect(document.activeElement).toBe(selected);
      expect(selected.tabIndex).toBe(0);
      expect(document.getElementById(selected.getAttribute("aria-controls")!)).toBe(screen.getByRole("tabpanel"));
      expect(screen.getAllByRole("tab", { selected: false }).every(tab => tab.tabIndex === -1)).toBe(true);
    };
    move("ArrowRight", "navOptimize");
    move("ArrowLeft", "navPowerPlan");
    move("Home", "navOptimize");
    move("End", "navPowerPlan");
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_powerplan_list", undefined));
  });

  it("filters beginner tabs and confirms expert search results before switching", async () => {
    localStorage.setItem("ui.mode", "beginner");
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    render(<App />);
    fireEvent.click(screen.getByText("navPowerPlan", { selector: ".tool-card b" }));
    expect(screen.queryByRole("tab", { name: "tabAdvanced" })).toBeNull();
    expect(screen.getAllByRole("tab")).toHaveLength(7);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    search.focus();
    const lookup = () => fireEvent.change(search, { target: { value: "latency" } });
    lookup();
    fireEvent.keyDown(search, { key: "Escape" });
    expect(search).toHaveProperty("value", "");
    lookup();
    const hit = await screen.findByRole("button", { name: /navLatency.*expertAvailable/ });
    fireEvent.click(hit);
    expect(localStorage.getItem("ui.mode")).toBe("beginner");
    fireEvent.click(hit);
    expect(confirm).toHaveBeenCalledTimes(2);
    confirm.mockRestore();
    expect(localStorage.getItem("ui.mode")).toBe("expert");
    expect(screen.getByRole("tab", { name: "tabDiagnostics", selected: true })).toBeTruthy();
    expect(screen.getByRole("tab", { name: "navLatency", selected: true })).toBeTruthy();
    await screen.findByRole("button", { name: "latStartRecording" });
  });

  it("checks internal links before leaving a beginner page", async () => {
    localStorage.setItem("ui.mode", "beginner");
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    render(<App />);
    fireEvent.click(screen.getByText("internal link"));
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining("modeSwitchExpert"));
    expect(screen.getByText("dashboard-body")).toBeTruthy();
    fireEvent.click(screen.getByText("internal link"));
    expect(localStorage.getItem("ui.mode")).toBe("expert");
    expect(await screen.findByRole("tab", { name: "navLatency", selected: true })).toBeTruthy();
    confirm.mockRestore();
  });

  it.each([null, { tasks: [], error: "busy" }, { tasks: {} }])("retries an invalid task source %j", async (data) => {
    const base = invoke.getMockImplementation()!;
    let first = true;
    invoke.mockImplementation(async (command: string, ...rest: unknown[]) => {
      if (command === "cmd_schedtasks_list" && first) { first = false; return data; }
      return base(command, ...rest);
    });
    render(<App />);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    fireEvent.change(search, { target: { value: "Discord" } });
    await screen.findAllByText("Discord", { selector: ".tool-card b" });
    fireEvent.change(search, { target: { value: "Backup" } });
    expect(await screen.findAllByText("Backup", { selector: ".tool-card b" })).toHaveLength(2);
  });

  it("keeps usable search results from a partial list without retrying it", async () => {
    const base = invoke.getMockImplementation()!;
    let reads = 0;
    invoke.mockImplementation(async (command: string, ...rest: unknown[]) => {
      if (command === "cmd_startup_list") {
        reads++;
        return { errors: ["unreadable folder"], items: [null, {}, { name: "PartialExample", scope: "hkcu_run" }] };
      }
      return base(command, ...rest);
    });
    render(<App />);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    fireEvent.change(search, { target: { value: "PartialExample" } });
    await screen.findByText("PartialExample", { selector: ".tool-card b" });
    fireEvent.change(search, { target: { value: "Backup" } });
    await screen.findAllByText("Backup", { selector: ".tool-card b" });
    expect(reads).toBe(1);
  });

  it("shows feature hits while another source is still loading and retries a failed one", async () => {
    const base = invoke.getMockImplementation()!;
    let failures = 1;
    invoke.mockImplementation((command: string, ...rest: unknown[]) => {
      if (command === "cmd_services_list") return new Promise(() => {});
      if (command === "cmd_schedtasks_list" && failures-- > 0) return Promise.reject(new Error("busy"));
      return base(command, ...rest);
    });
    render(<App />);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    fireEvent.change(search, { target: { value: "Discord" } });
    expect(await screen.findAllByText("Discord", { selector: ".tool-card b" })).toHaveLength(2);
    fireEvent.change(search, { target: { value: "Backup" } });
    expect(await screen.findAllByText("Backup", { selector: ".tool-card b" })).toHaveLength(2);
    const count = (name: string) => invoke.mock.calls.filter(([command]) => command === name).length;
    expect([count("cmd_services_list"), count("cmd_startup_list"), count("cmd_schedtasks_list")]).toEqual([1, 1, 2]);
  });
  it("finds the Copilot sign-in task and toggles only that startup entry", async () => {
    render(<App />);
    fireEvent.change(screen.getByRole("textbox", { name: "navSearchTools" }), { target: { value: "Copilot" } });
    fireEvent.click(await screen.findByText("Microsoft Copilot", { selector: ".tool-card b" }));
    const toggle = await screen.findByRole("switch", { name: "Microsoft Copilot" });
    expect(toggle.getAttribute("aria-checked")).toBe("true");
    fireEvent.click(toggle);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_startup_toggle", {
      scope: "copilot_startup_task", name: "Microsoft Copilot", enable: false,
    }));
    await waitFor(() => expect(pendingOperations.getSnapshot()).toBe(0));
  });

  it("hides the tutorial on final completion and reopens with its progress intact", async () => {
    render(<App />);
    const toggle = screen.getByRole("button", { name: "tutorialTitle" });
    fireEvent.click(toggle);
    fireEvent.change(screen.getByRole("combobox", { name: "tutorialChoose" }), { target: { value: "verify" } });
    fireEvent.click(screen.getByRole("button", { name: "tutorialDone" }));
    expect(screen.queryByRole("region", { name: "tutorialTitle" })).toBeNull();
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(document.activeElement).toBe(toggle);
    fireEvent.click(toggle);
    expect(screen.getByRole("combobox", { name: "tutorialChoose" })).toHaveProperty("value", "verify");
    expect(screen.getByRole("option", { name: /tutorial_verify_title.*tutorial_status_done/ })).toBeTruthy();
  });

  it("links tutorial steps to existing tools with matching mode restrictions", () => {
    const tools = buildNav(key => key).flatMap(group => group.items);
    for (const step of tutorialSteps) {
      for (const link of step.links) {
        const tool = tools.find(item => item.id === link.tool);
        expect(tool, link.tool).toBeDefined();
        expect(!!link.expert, link.tool).toBe(!tool!.basic);
      }
    }
  });

  it("switches expert mode explicitly and keeps tutorial navigation inside the operation guard", async () => {
    localStorage.setItem("ui.mode", "beginner");
    const work = deferred<any>();
    const fallback = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, ...args: any[]) => command === "cmd_run_benchmark" ? work.promise : fallback(command, ...args));
    await openBenchmark();
    fireEvent.click(screen.getByRole("button", { name: "tutorialTitle" }));
    expect(screen.getByRole("combobox", { name: "tutorialChoose" })).toHaveProperty("value", "scan");
    expect(screen.queryByRole("button", { name: "modeSwitchExpert" })).toBeNull();
    fireEvent.change(screen.getByRole("combobox", { name: "tutorialChoose" }), { target: { value: "timer" } });
    fireEvent.click(screen.getByRole("button", { name: "modeSwitchExpert" }));
    expect(localStorage.getItem("ui.mode")).toBe("expert");
    fireEvent.change(screen.getByRole("combobox", { name: "tutorialChoose" }), { target: { value: "startup" } });
    fireEvent.click(screen.getAllByRole("button", { name: "benchRunButton" })[0]);
    expect(screen.getByRole("button", { name: "navStartup →" })).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("button", { name: "navStartup →" }));
    expect(screen.getByText("benchTitle")).toBeTruthy();
    await act(async () => work.resolve({ kind: "cpu", singleMBs: 1, multiMBs: 2, threads: 2, scaling: 2 }));
    fireEvent.click(screen.getByRole("button", { name: "navStartup →" }));
    await screen.findAllByText("Discord");
    expect(screen.queryByText("benchTitle")).toBeNull();
    expect(screen.queryByRole("combobox", { name: "tutorialChoose" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /tutorialReturn/ }));
    expect(screen.getByRole("combobox", { name: "tutorialChoose" })).toHaveProperty("value", "startup");
    expect(JSON.parse(localStorage.getItem("ui.tutorial.v1")!).statuses).toEqual({});
  });

  it.each(["resolve", "reject"])("keeps benchmark feedback mounted until %s", async outcome => {
    const work = deferred<any>();
    const fallback = invoke.getMockImplementation()!;
    invoke.mockImplementation((command: string, ...args: any[]) => command === "cmd_run_benchmark" ? work.promise : fallback(command, ...args));
    await openBenchmark();
    fireEvent.click(screen.getAllByRole("button", { name: "benchRunButton" })[0]);
    fireEvent.click(screen.getByTitle("navDashboard"));
    expect(screen.getByText(/Aktion läuft/)).toBeTruthy();
    expect(screen.getByText("benchTitle")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "beginner", exact: true }));
    expect(localStorage.getItem("ui.mode")).toBe("expert");
    await act(async () => {
      if (outcome === "resolve") work.resolve({ kind: "cpu", singleMBs: 123, multiMBs: 456, threads: 2, scaling: 3 });
      else work.reject(new Error("benchmark failed"));
    });
    expect(screen.getByText(outcome === "resolve" ? "123 MB/s" : /benchmark failed/)).toBeTruthy();
    fireEvent.click(screen.getByTitle("navDashboard"));
    expect(screen.getByText("dashboard-body")).toBeTruthy();
  });

  it("keeps the page mounted while searching and targets distinct duplicate names", async () => {
    render(<App />);
    const errors = vi.spyOn(console, "error");
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    fireEvent.change(search, { target: { value: "Discord" } });
    const results = await screen.findAllByText("Discord", { selector: ".tool-card b" });
    expect(results).toHaveLength(2);
    fireEvent.click(results[1]);
    await waitFor(() => expect(document.querySelector('.feature-focus')?.getAttribute('data-focus-id')).toBe(JSON.stringify(["hklm_run", "Discord"])));
    fireEvent.change(search, { target: { value: "Discord" } });
    fireEvent.click((await screen.findAllByText("Discord", { selector: ".tool-card b" }))[0]);
    await waitFor(() => expect(document.querySelector('.feature-focus')?.getAttribute('data-focus-id')).toBe(JSON.stringify(["hkcu_run", "Discord"])));
    fireEvent.change(search, { target: { value: "Backup" } });
    fireEvent.click((await screen.findAllByRole("button", { name: /Backup/ }))[1]);
    await waitFor(() => expect(document.querySelector('.feature-focus')?.getAttribute('data-focus-id')).toBe(JSON.stringify(["\\Two\\", "Backup"])));
    expect(errors.mock.calls.filter(args => String(args[0]).includes("same key"))).toEqual([]);
  });

  it("tracks installation through the authoritative command promise", async () => {
    const work = deferred<void>();
    invoke.mockReturnValue(work.promise);
    const result = api.swInstall(["Example.App"]);
    expect(pendingOperations.getSnapshot()).toBe(1);
    work.resolve();
    await result;
    expect(pendingOperations.getSnapshot()).toBe(0);
  });

  it("retains WPR controls after navigation and a failed cancellation", async () => {
    render(<App />);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    fireEvent.change(search, { target: { value: "latency" } });
    fireEvent.click(await screen.findByRole("button", { name: /navLatency/ }));
    fireEvent.click(await screen.findByRole("button", { name: "latStartRecording" }));
    await screen.findByRole("button", { name: "latStopSave" });
    fireEvent.click(screen.getByTitle("navDashboard"));
    fireEvent.change(search, { target: { value: "latency" } });
    fireEvent.click(await screen.findByRole("button", { name: /navLatency/ }));
    expect(screen.getByRole("button", { name: "latStopSave" })).toBeTruthy();
    invoke.mockRejectedValueOnce(new Error("cancel failed"));
    fireEvent.click(screen.getByRole("button", { name: "cancel", exact: true }));
    await screen.findByText(/cancel failed/);
    expect(invoke).toHaveBeenLastCalledWith("cmd_wpr_status", undefined);
    expect(screen.getByRole("button", { name: "latStopSave" })).toBeTruthy();
  });

  it("drops a process-kill confirmation on navigation and reloads process state", async () => {
    render(<App />);
    const search = screen.getByRole("textbox", { name: "navSearchTools" });
    const open = async () => {
      fireEvent.change(search, { target: { value: "processes" } });
      fireEvent.click(await screen.findByRole("button", { name: /navProcesses/ }));
      await screen.findByText("game.exe");
    };
    await open();
    fireEvent.click(screen.getByRole("button", { name: "procKill" }));
    expect(screen.getByRole("button", { name: "confirm", exact: true })).toBeTruthy();
    fireEvent.click(screen.getByTitle("navDashboard"));
    await open();
    expect(screen.queryByRole("button", { name: "confirm", exact: true })).toBeNull();
    expect(invoke.mock.calls.filter(([command]) => command === "cmd_proc_list")).toHaveLength(2);
    expect(invoke.mock.calls.some(([command]) => command === "cmd_proc_close")).toBe(false);
  });

  it("holds self-update navigation after download until installation resolves", async () => {
    const work = deferred<void>();
    checkUpdate.mockResolvedValue({ version: "2.0.0", downloadAndInstall: (progress: (event: any) => void) => {
      progress({ event: "Finished" });
      return work.promise;
    } });
    render(<App />);
    fireEvent.change(screen.getByRole("textbox", { name: "navSearchTools" }), { target: { value: "updates" } });
    fireEvent.click(await screen.findByRole("button", { name: /navUpdates/ }));
    fireEvent.click(await screen.findByRole("button", { name: "updDownloadBtn" }));
    expect(screen.queryByRole("button", { name: "updRestartBtn" })).toBeNull();
    fireEvent.click(screen.getByTitle("navDashboard"));
    expect(screen.getByText(/Aktion läuft/)).toBeTruthy();
    await act(async () => work.resolve());
    expect(screen.getByRole("button", { name: "updRestartBtn" })).toBeTruthy();
  });

  it("does not restart hardware polling after a late response to an unmounted page", async () => {
    vi.useFakeTimers();
    const work = deferred<any>();
    invoke.mockReturnValue(work.promise);
    const page = render(<HwMonitor />);
    page.unmount();
    await act(async () => work.resolve({}));
    await vi.advanceTimersByTimeAsync(30_000);
    expect(invoke.mock.calls.filter(([command]) => command === "cmd_hw_full")).toHaveLength(1);
  });

  it("unsubscribes and stops the live monitor when leaving", async () => {
    const page = render(<Monitor />);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_start_monitor", undefined));
    page.unmount();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_stop_monitor", undefined));
    expect(unlisten).toHaveBeenCalled();
    expect(pendingOperations.getSnapshot()).toBe(0);
  });
});
