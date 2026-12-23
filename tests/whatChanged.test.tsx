import React from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import type { ChangeEvent } from "../src/api";
import { changesDe, changesEn, changesEs, changesFr, changesPl, changesPt, changesRu, changesSv, changesTr } from "../src/locales/changes";
import WhatChanged, { toLocalInput } from "../src/pages/WhatChanged";

vi.mock("../src/api", () => ({ api: {
  changesReport: vi.fn(), changesMarkGood: vi.fn(), recoveryUndo: vi.fn(), startupToggle: vi.fn(),
  driversOpenDevmgr: vi.fn(), openWindowsSettings: vi.fn(),
} }));

const now = Date.now();
const event = (e: Partial<ChangeEvent>): ChangeEvent => ({
  kind: "app", key: "k", name: "n", before: null, after: "1", from: now - 5000, to: now - 1000, date: null, dayOnly: false, current: true, details: [], ...e,
});
const respond = (events: ChangeEvent[], extra = {}) =>
  vi.mocked(api.changesReport).mockResolvedValue({ events, good: [], trackedSince: now - 9000, errors: [], ...extra });
const row = async (name: string) => (await screen.findByText(name)).closest(".finding-row") as HTMLElement;
const go = vi.fn();

beforeEach(() => { vi.clearAllMocks(); vi.stubGlobal("confirm", vi.fn(() => true)); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it("shows versions, highlights likely causes and links to the right tool", async () => {
  respond([
    event({ kind: "gpuDriver", key: "gpu", name: "RTX 4080", before: "32.1", after: "32.2" }),
    event({ kind: "app", key: "a", name: "Discord", before: "1.0", after: "1.1" }),
    event({ kind: "app", key: "b", name: "Old tool", before: "3", after: null }),
    event({ kind: "setting", key: "hags_on", name: "HAGS", before: "applied", after: "not_applied" }),
  ]);
  render(<WhatChanged go={go} />);
  const gpu = await row("RTX 4080");
  expect(gpu.textContent).toContain("32.1 → 32.2");
  expect(gpu.textContent).toContain(changesDe.wcFirst);
  expect((await row("Discord")).textContent).not.toContain(changesDe.wcFirst);
  expect(within(await row("Old tool")).queryByRole("button")).toBeNull();

  fireEvent.click(within(gpu).getByRole("button"));
  await screen.findByText(changesDe.wcDriverHint);
  expect(api.driversOpenDevmgr).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByRole("button", { name: changesDe.wcActSetting }));
  expect(go).toHaveBeenCalledWith("optimize", "hags_on");
});

it("offers no switch once the startup entry has changed again", async () => {
  vi.mocked(api.changesReport).mockResolvedValue({ events: [event({ kind: "startup", key: "hkcu_run|A", name: "A", before: "on", after: "off", current: false })], good: [], trackedSince: now, errors: [] });
  render(<WhatChanged go={go} />);
  await screen.findByText("A");
  expect(screen.queryByRole("button", { name: changesDe.wcActStartupOn })).toBeNull();
});

it("switches only the newest state of a startup entry, including names with a separator", async () => {
  respond([
    event({ kind: "startup", key: "hkcu_run|A|B", name: "A|B", before: "off", after: "on", to: now - 1000 }),
    event({ kind: "startup", key: "hkcu_run|A|B", name: "A|B", before: "on", after: "off", to: now - 2000 }),
  ]);
  render(<WhatChanged go={go} />);
  fireEvent.click(await screen.findByRole("button", { name: changesDe.wcActStartupOff }));
  expect(screen.queryByRole("button", { name: changesDe.wcActStartupOn })).toBeNull();
  await waitFor(() => expect(api.startupToggle).toHaveBeenCalledWith("hkcu_run", "A|B", false));
  await waitFor(() => expect(api.changesReport).toHaveBeenCalledTimes(2));
});

it("undoes a session only after confirmation and reports a partial result", async () => {
  respond([event({ kind: "journal", key: "s1", name: "Optimize", details: ["HAGS", "Game Mode"] })]);
  vi.mocked(api.recoveryUndo).mockResolvedValue({ results: [{ id: "1", ok: true, error: null }, { id: "2", ok: false, error: "conflict" }] });
  vi.mocked(window.confirm).mockReturnValueOnce(false);
  render(<WhatChanged go={go} />);
  const button = await screen.findByRole("button", { name: changesDe.wcActUndo });
  fireEvent.click(button);
  expect(api.recoveryUndo).not.toHaveBeenCalled();
  fireEvent.click(button);
  await screen.findByText(changesDe.wcUndoPartial);
  expect(api.recoveryUndo).toHaveBeenCalledWith("s1");
  expect(vi.mocked(window.confirm).mock.calls[1][0]).toContain("Game Mode");
});

it("compares with the last good state and discloses unreadable data", async () => {
  respond([], { good: [now - 8000, now - 4000], errors: ["drivers: denied"] });
  render(<WhatChanged go={go} />);
  await screen.findByText(changesDe.wcEmpty);
  expect(screen.getByText(/drivers: denied/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: new RegExp(changesDe.wcLastGood) }));
  await waitFor(() => expect(api.changesReport).toHaveBeenLastCalledWith(now - 4000));
});

it("shows a failed report instead of an empty timeline", async () => {
  vi.mocked(api.changesReport).mockRejectedValue("broken");
  render(<WhatChanged go={go} />);
  expect((await screen.findByRole("alert")).textContent).toContain("broken");
  expect(screen.queryByText(changesDe.wcEmpty)).toBeNull();
});

it("round-trips the date input in local time", () => {
  const minute = Math.floor(now / 60_000) * 60_000;
  expect(new Date(toLocalInput(minute)).getTime()).toBe(minute);
});

it("keeps the placeholders in every language", () => {
  const holes = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join();
  for (const texts of [changesEn, changesEs, changesFr, changesPt, changesPl, changesRu, changesTr, changesSv])
    for (const key of Object.keys(changesDe) as (keyof typeof changesDe)[]) {
      expect(texts[key], key).toBeTruthy();
      expect(holes(texts[key]), key).toBe(holes(changesDe[key]));
    }
});
