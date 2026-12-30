import React from "react";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import Dashboard from "../src/pages/Dashboard";
import Benchmark from "../src/pages/Benchmark";
import Profiles from "../src/pages/Profiles";
import GameProfiles from "../src/pages/GameProfiles";
import CtxMenuCleaner from "../src/pages/CtxMenuCleaner";
import Hardware from "../src/pages/Hardware";
import OptimizeMyPc from "../src/pages/OptimizeMyPc";

const api = vi.hoisted(() => ({
  analyze: vi.fn(), benchHistory: vi.fn(), profileList: vi.fn(), ctxmenuList: vi.fn(),
  gameList: vi.fn(), gameSwitcherStatus: vi.fn(), fullScan: vi.fn(), bootAnalysis: vi.fn(), optimizeApply: vi.fn(),
}));
vi.mock("../src/api", () => ({ api, fmtAge: () => "now" }));
vi.mock("../src/i18n", () => {
  const t = (key: string) => key;
  return { useLang: () => ({ t, lang: "en" }) };
});
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null, HwProfileCard: () => null }));
vi.mock("../src/components/FpsMeasure", () => ({ FpsMeasure: () => null }));
vi.mock("../src/hooks/useHealthScan", () => {
  const scan = { items: [{ id: "sample", name: "Sample", oneClick: true, benefit: "", when: "" }] };
  return { useHealthScan: () => ({ scan }), rescanHealth: async () => {} };
});

afterEach(() => { cleanup(); vi.resetAllMocks(); });

it("shows no clean bill of health until a successful retry", async () => {
  api.analyze.mockRejectedValueOnce("offline").mockResolvedValueOnce({ data: { healthScore: 100, findings: [] } });
  const { container } = render(<Dashboard mode="basic" go={vi.fn()} />);
  const stats = container.querySelector(".dashboard-stats")!;
  expect(stats.textContent).not.toMatch(/0|✓/);
  await screen.findByRole("alert");
  expect(stats.textContent).not.toMatch(/0|✓/);
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await waitFor(() => expect(stats.textContent).toContain("✓"));
  expect(api.analyze).toHaveBeenLastCalledWith(true);
  api.analyze.mockResolvedValueOnce({ data: { error: "scan failed" } });
  fireEvent.click(screen.getByText(/dashReanalyze/));
  expect(stats.textContent).not.toContain("✓");
  await screen.findByRole("alert");
  expect(stats.textContent).not.toMatch(/0|✓/);
});

it.each([
  ["history", api.benchHistory, <Benchmark />, []],
  ["profiles", api.profileList, <Profiles admin />, []],
  ["context menu", api.ctxmenuList, <CtxMenuCleaner admin />, { entries: [] }],
  ["hardware", api.fullScan, <Hardware mode="basic" />, { data: { cpu: [] } }],
] as const)("retries unread %s without offering bulk changes or showing an empty result", async (_, read, page, response) => {
  read.mockRejectedValueOnce("offline").mockResolvedValueOnce(response);
  const { container } = render(page);
  await screen.findByRole("alert");
  expect(container.querySelector(".spinner")).toBeNull();
  expect(screen.queryByText("benchNoRuns")).toBeNull();
  expect(screen.queryByText(/ctxmenuDisableAllBloat|ctxmenuReenableAll/)).toBeNull();
  await act(async () => fireEvent.click(within(screen.getByRole("alert")).getByRole("button")));
  expect(read).toHaveBeenCalledTimes(2);
  expect(screen.queryByRole("alert")).toBeNull();
  if (read === api.benchHistory) expect(screen.getByText("benchNoRuns")).toBeTruthy();
  if (read === api.ctxmenuList) expect(screen.getByText(/ctxmenuDisableAllBloat/)).toBeTruthy();
});

it("keeps boot history retryable after a section error", async () => {
  api.fullScan.mockResolvedValue({ data: { cpu: [] } });
  api.bootAnalysis.mockResolvedValueOnce({ error: "offline" }).mockResolvedValueOnce([]);
  render(<Hardware mode="basic" />);
  fireEvent.click(await screen.findByText("hwAnalyzeBootHistory"));
  await screen.findByRole("alert");
  expect(screen.queryByText("hwNoBootEvents")).toBeNull();
  fireEvent.click(screen.getByText("hwAnalyzeBootHistory"));
  await screen.findByText("hwNoBootEvents");
});

it("waits for both the game list and switcher status", async () => {
  let resolve!: (value: unknown) => void;
  api.gameList.mockReturnValue(new Promise(done => { resolve = done; }));
  api.gameSwitcherStatus.mockResolvedValue({ enabled: false, defaultPreset: "balanced" });
  await act(async () => { render(<GameProfiles />); });
  expect(screen.queryByText("gameprofDisabled")).toBeNull();
  expect(screen.queryByText(/gameprofGamesInDb/)).toBeNull();
  for (const control of screen.getAllByRole("button")) expect(control).toHaveProperty("disabled", true);
  await act(async () => resolve([]));
  expect(screen.getByText("gameprofDisabled")).toHaveProperty("disabled", false);
});

it.each([
  [["failed"], "omFailed", false],
  [["already", "skipped"], "omUnchanged", false],
  [["verified", "failed"], "omPartial", true],
  [["needsRestart"], "omNotMeasured", true],
  [["unverified"], "omOut_unverified", true],
] as const)("only offers undo when something may have changed in %j", async (outcomes, message, changed) => {
  api.optimizeApply.mockResolvedValue({
    summary: Object.fromEntries(outcomes.map(outcome => [outcome, 1])),
    results: outcomes.map(outcome => ({ id: outcome, name: outcome, outcome, detail: "" })),
  });
  render(<OptimizeMyPc admin go={vi.fn()} />);
  fireEvent.click(screen.getByText(/omApprove/));
  await screen.findByText("omResults");
  expect(screen.getAllByText(message).length).toBeGreaterThan(0);
  expect(!!screen.queryByText("omUndoHint")).toBe(changed);
  expect(!!screen.queryByText("omNotMeasured")).toBe(message === "omNotMeasured");
});
