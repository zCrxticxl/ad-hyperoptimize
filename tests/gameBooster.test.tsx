import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import GameBooster from "../src/pages/GameBooster";
import GameProfiles from "../src/pages/GameProfiles";
import { RebarCard } from "../src/components/deep/RebarCard";
import { PregameCard } from "../src/components/diag/PregameCard";

const { invoke, events, t } = vi.hoisted(() => ({
  invoke: vi.fn(), events: new Map<string, Function>(), t: (key: string) => key,
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: Function) => { events.set(name, handler); return () => events.delete(name); },
}));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t, lang: "en" }) }));
vi.mock("../src/components/HwWarnings", () => ({ HwWarnings: () => null }));

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  invoke.mockReset();
});

it("resets confirmation on edits and refresh, sends precise identities for both actions", async () => {
  const started = "639321709911112222";
  invoke.mockImplementation(async (cmd: string) => {
    switch (cmd) {
      case "cmd_gameboost_running_games": return { games: [{ Id: 41, Name: "Game", started }] };
      case "cmd_gameboost_get_status": return { active: false, quick: [] };
      case "cmd_gameboost_background_procs": return { procs: [{ Id: 42, Name: "Spotify", started }] };
      default: return "ok";
    }
  });
  render(<GameBooster admin />);
  const select = async () => {
    fireEvent.click(await screen.findByRole("checkbox"));
    fireEvent.click(screen.getByText(/gameboostKill /));
  };
  await select();
  fireEvent.click(screen.getByRole("checkbox"));
  expect(screen.queryByText("gameboostKillConfirmBtn")).toBeNull();
  await select();
  fireEvent.click(screen.getByText(/gameboostRefresh/));
  await screen.findByRole("checkbox");
  expect(screen.queryByText("gameboostKillConfirmBtn")).toBeNull();
  await select();
  await act(async () => { fireEvent.click(screen.getByText("gameboostKillConfirmBtn")); });
  expect(invoke).toHaveBeenCalledWith("cmd_gameboost_kill_background", { pids: [{ pid: 42, started }] });
  await act(async () => { fireEvent.click(screen.getByText(/⚡ gameboostBoost/)); });
  expect(invoke).toHaveBeenCalledWith("cmd_gameboost_start", { pid: 41, started });
});

it.each([true, false])("allows partial ReBAR undo and locks every switch (BIOS %s)", async systemRebar => {
  invoke.mockResolvedValueOnce({ systemRebar, games: [
    { exe: "one.exe", profile: true, byApp: true, forced: false },
    { exe: "two.exe", profile: true, byApp: false },
  ] }).mockImplementation(() => new Promise(() => {}));
  render(<RebarCard admin />);
  fireEvent.click(await screen.findByText("revert"));
  expect(invoke).toHaveBeenCalledWith("cmd_rebar_set", { exe: "one.exe", enable: false });
  expect((screen.getByRole("switch") as HTMLButtonElement).disabled).toBe(true);
});

it("reports a failed pause without offering resume", async () => {
  invoke.mockImplementation(async (cmd: string) => cmd === "cmd_pregame_scan"
    ? { activities: [{ activity: "onedrive", pausable: true, processes: [] }], paused: null }
    : { ok: false, done: { onedrive: false }, notes: ["still running"] });
  render(<PregameCard admin />);
  fireEvent.click(await screen.findByText(/prePause/));
  expect(await screen.findByText(/preIncomplete.*✗ preAct_onedrive.*still running/)).toBeTruthy();
  expect(screen.queryByText(/preResume/)).toBeNull();
});

it("locks both profile controls through the status refresh", async () => {
  invoke.mockImplementation(async (cmd: string) => cmd === "cmd_game_list" ? [] : { enabled: true });
  render(<GameProfiles />);
  const toggle = await screen.findByText("gameprofEnabled");
  invoke.mockResolvedValueOnce({ ok: true }).mockImplementation(() => new Promise(() => {}));
  await act(async () => { fireEvent.click(toggle); });
  expect((toggle as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByText(/gameprofPresetQuality/) as HTMLButtonElement).disabled).toBe(true);
});

it("displays the actual power plan and gives each notification its own lifetime", async () => {
  invoke.mockImplementation(async (cmd: string) => cmd === "cmd_game_list" ? [] : { enabled: true });
  render(<GameProfiles />);
  await screen.findByText("gameprofEnabled");
  vi.useFakeTimers();
  await act(async () => { events.get("game-detected")!({ payload: { name: "Game", preset: "quality", powerPlan: "high_performance" } }); });
  expect(screen.getByText(/gameprofPlanHighPerformance/)).toBeTruthy();
  act(() => vi.advanceTimersByTime(3400));
  await act(async () => { events.get("game-exited")!({ payload: { error: "restore failed" } }); });
  act(() => vi.advanceTimersByTime(200));
  expect(screen.getByText(/restore failed/)).toBeTruthy();
  act(() => vi.advanceTimersByTime(3400));
  expect(screen.queryByText(/restore failed/)).toBeNull();
});
