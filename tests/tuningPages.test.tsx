import React from "react";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import GpuTweaks from "../src/pages/GpuTweaks";
import PerfTweaks from "../src/pages/PerfTweaks";
import ScheduledTasks from "../src/pages/ScheduledTasks";
import Latency from "../src/pages/Latency";
import HealthCheck from "../src/pages/HealthCheck";
import CtxMenuCleaner from "../src/pages/CtxMenuCleaner";

vi.mock("../src/api", () => ({ api: {
  gpuScan: vi.fn(), gpuTweakApply: vi.fn(), schedTasksList: vi.fn(), schedTaskToggle: vi.fn(),
  wprStatus: vi.fn(async () => false), latencyCounters: vi.fn(), healthRun: vi.fn(),
  ctxmenuList: vi.fn(), ctxmenuEnableAll: vi.fn(), ctxmenuToggle: vi.fn(),
  pagefileInfo: vi.fn(), timerGet: async () => ({}), ramInfo: async () => ({}),
  perfOpenEntries: async () => ({}), netAdapters: async () => ({}), msiList: async () => ({}),
} }));
vi.mock("../src/hooks/useHwProfile", () => ({ useHwProfile: () => null }));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null, RiskNotice: () => null, RiskBadge: () => null }));
vi.mock("../src/i18n", async importOriginal => ({
  ...await importOriginal<typeof import("../src/i18n")>(),
  useLang: () => ({ lang: "en", t: (key: string) => key }),
}));

beforeEach(() => { vi.clearAllMocks(); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.restoreAllMocks(); });

it("requires the explicit warning button for High even without a hardware profile", async () => {
  vi.mocked(api.gpuScan).mockResolvedValue({ vendor: "amd", supported: true, driverKey: "key",
    tweaks: [{ id: "high", name: "Compute", category: "GPU", risk: "High", status: "not_applied" }] });
  render(<GpuTweaks admin />);
  const toggle = await screen.findByRole("switch");
  fireEvent.click(toggle);
  expect(screen.getByRole("alert").textContent).toContain("gpuHighRiskWarning");
  fireEvent.click(toggle);
  expect(api.gpuTweakApply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: /applyAnyway/ }));
  await waitFor(() => expect(api.gpuTweakApply).toHaveBeenCalledWith("high", "key"));
});

it("keeps the edited page file path across a performance refresh", async () => {
  vi.mocked(api.pagefileInfo).mockResolvedValue({ files: [{ path: "C:\\pagefile.sys" }] });
  render(<PerfTweaks admin />);
  fireEvent.click(await screen.findByText(/perfPagefileCustomSize/));
  const path = screen.getByDisplayValue("C:\\pagefile.sys") as HTMLInputElement;
  fireEvent.change(path, { target: { value: "D:\\pagefile.sys" } });
  await act(async () => { window.dispatchEvent(new Event("perf-changed")); });
  expect(api.pagefileInfo).toHaveBeenCalledTimes(2);
  expect(path.value).toBe("D:\\pagefile.sys");
});

it("rejects empty or malformed counter samples and accepts a valid retry", async () => {
  const row = { core: "0", avgDpcPct: 1, maxDpcPct: 2, avgIntPct: 3, avgDpcRate: 42 };
  render(<Latency />);
  for (const sample of [null, [], [row, null], { ...row, avgDpcRate: null }]) {
    vi.mocked(api.latencyCounters).mockResolvedValueOnce(sample);
    fireEvent.click(screen.getByText("latSampleCounters"));
    expect((await screen.findByRole("alert")).textContent).toContain("latCountersMissing");
  }
  vi.mocked(api.latencyCounters).mockResolvedValueOnce(row);
  fireEvent.click(screen.getByText("latSampleCounters"));
  expect(await screen.findByText("42")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("discards stale task controls until a successful retry", async () => {
  const list = { tasks: [{ name: "Task", path: "\\", enabled: true, isBloat: true, reason: "", origin: "windows" }], bloatCount: 1 };
  vi.mocked(api.schedTasksList).mockResolvedValueOnce(list).mockRejectedValueOnce("offline").mockResolvedValue(list);
  render(<ScheduledTasks admin />);
  fireEvent.click(await screen.findByRole("switch"));
  await screen.findByRole("alert");
  expect(screen.queryByRole("switch")).toBeNull();
  expect(screen.queryByText("schedLoading")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "retryCheck" }));
  expect(await screen.findByRole("switch")).toBeTruthy();
});

it("replaces a previous clean health result with unknown after a timeout", async () => {
  HTMLElement.prototype.scrollTo = vi.fn();
  vi.mocked(api.healthRun).mockResolvedValueOnce({ result: "clean", output: "" }).mockRejectedValueOnce("timeout");
  render(<HealthCheck admin />);
  const run = screen.getAllByText("run")[0];
  fireEvent.click(run);
  await screen.findByText("✔ clean");
  fireEvent.click(run);
  expect(screen.queryByText("✔ clean")).toBeNull();
  expect(await screen.findByText("? unknown")).toBeTruthy();
});

it("locks individual context menu switches while a bulk change is running", async () => {
  vi.stubGlobal("confirm", () => true);
  vi.mocked(api.ctxmenuList).mockResolvedValue({ entries: [{ path: "a", name: "A", desc: "", present: true, enabled: true }] });
  vi.mocked(api.ctxmenuEnableAll).mockReturnValue(new Promise(() => {}));
  render(<CtxMenuCleaner admin />);
  const toggle = await screen.findByRole("switch") as HTMLButtonElement;
  fireEvent.click(screen.getByText(/ctxmenuReenableAll/));
  expect(toggle.disabled).toBe(true);
  fireEvent.click(toggle);
  expect(api.ctxmenuToggle).not.toHaveBeenCalled();
});
