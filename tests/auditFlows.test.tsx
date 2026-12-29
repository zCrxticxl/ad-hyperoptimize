import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import Dashboard from "../src/pages/Dashboard";
import GameBooster from "../src/pages/GameBooster";
import Latency from "../src/pages/Latency";
import SoftwareInstaller from "../src/pages/SoftwareInstaller";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null, HwProfileCard: () => null }));

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

it("never declares a partial scan healthy and keeps known deductions visible", async () => {
  const analysis = (score: number | null) => ({
    time: new Date().toISOString(),
    data: {
      healthScore: score, incompleteSections: ["systemDrive"],
      findings: score === null ? [] : [{ code: "disk_health_warning", severity: 3, params: {}, tweakIds: [] }],
    },
  });
  invoke.mockResolvedValueOnce(analysis(null)).mockResolvedValueOnce(analysis(92));
  render(<Dashboard mode="expert" go={vi.fn()} />);
  await screen.findByText("dashIncomplete");
  expect(screen.queryByText("dashNoIssues")).toBeNull();
  expect(screen.queryByText("dashSummaryNone")).toBeNull();
  expect(screen.queryByText("-")).toBeNull();
  fireEvent.click(screen.getByText(/dashReanalyze/));
  expect(await screen.findByText("92")).toBeTruthy();
  expect(screen.getByText("dashIncomplete")).toBeTruthy();
  expect(invoke).toHaveBeenLastCalledWith("cmd_analyze", { force: true });
});

it("binds Quick Boost confirmation to PID and the exact start ticks", async () => {
  let started = "639321709911112222";
  invoke.mockImplementation(async (command: string) => {
    switch (command) {
      case "cmd_gameboost_running_games": return { games: [{ Id: 41, Name: "Game", started }] };
      case "cmd_gameboost_get_status": return { active: false, pid: null, quick: [] };
      case "cmd_gameboost_background_procs": return { procs: [] };
      case "cmd_gameboost_quick_boost": return { pid: 41, restoreToken: "entry" };
      default: throw new Error(command);
    }
  });
  render(<GameBooster admin />);
  fireEvent.click(await screen.findByText("gameboostQuickBoost"));
  started = "639321709911112223";
  fireEvent.click(screen.getByText(/gameboostRefresh/));
  fireEvent.click(await screen.findByText("gameboostQuickBoost"));
  fireEvent.click(screen.getByText("apply"));
  await waitFor(() => expect(invoke).toHaveBeenCalledWith("cmd_gameboost_quick_boost", { pid: 41, started }));
  expect(await screen.findByText("gameboostQuickBoostUndo")).toBeTruthy();
});

it("offers stop and cancel after returning to an active WPR trace", async () => {
  invoke.mockResolvedValueOnce(true);
  render(<Latency />);
  expect(await screen.findByText("latStopSave")).toBeTruthy();
  expect(screen.queryByText("latStartRecording")).toBeNull();
  expect(invoke).toHaveBeenCalledWith("cmd_wpr_status", undefined);
});

it("retries software detection after WinGet becomes available", async () => {
  invoke.mockResolvedValueOnce([]).mockRejectedValueOnce(new Error("WinGet unavailable"))
    .mockResolvedValueOnce([]).mockResolvedValueOnce({});
  render(<SoftwareInstaller admin />);
  expect((await screen.findByRole("alert")).textContent).toContain("WinGet unavailable");
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await waitFor(() => expect(invoke).toHaveBeenCalledTimes(4));
  expect(screen.queryByRole("alert")).toBeNull();
});

it("puts an unfixable critical drive ahead of optimisation and still allows navigation", async () => {
  invoke.mockResolvedValueOnce({ data: { healthScore: 60, findings: [
    { code: "disk_health_warning", severity: 5, params: { name: "NVMe 1" }, tweakIds: [] },
  ] } });
  const go = vi.fn();
  render(<Dashboard mode="expert" go={go} />);
  const alert = await screen.findByRole("alert");
  const optimize = screen.getByRole("button", { name: "navAutoOpt" });
  expect(alert.textContent).toContain("NVMe 1");
  expect(alert.compareDocumentPosition(optimize) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(optimize.classList.contains("ghost")).toBe(true);
  fireEvent.click(optimize);
  expect(go).toHaveBeenCalledWith("autoopt");
});
