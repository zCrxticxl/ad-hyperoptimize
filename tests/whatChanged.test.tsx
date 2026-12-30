import React from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import type { ChangeEvent } from "../src/api";
import { changesDe, changesEn, changesEs, changesFr, changesPl, changesPt, changesRu, changesSv, changesTr } from "../src/locales/changes";
import WhatChanged, { toLocalInput } from "../src/pages/WhatChanged";

vi.mock("../src/api", () => ({ api: {
  guardScan: vi.fn(), guardAgain: vi.fn(), serviceSetStartup: vi.fn(), schedTaskToggle: vi.fn(),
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

beforeEach(() => {
  localStorage.clear();
  vi.mocked(api.guardScan).mockResolvedValue({ findings: [], unreadable: [], appError: false });
  vi.clearAllMocks(); vi.stubGlobal("confirm", vi.fn(() => true)); });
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

const drift = {
  id: "s1", name: "Service startup: Example", detail: "Example", tweak: "service:Example", tool: "services",
  status: "alreadyOriginal", target: { kind: "Service", value: "Disabled" },
  current: { kind: "Service", value: "Manual" }, action: { kind: "service", name: "Example", mode: "Disabled" },
} as const;
const scan = { findings: [drift], unreadable: [], appError: false };

it("checks after the timeline and shows an empty guard", async () => {
  respond([]);
  render(<WhatChanged go={go} />);
  await screen.findByText("Keine Änderungen erfordern deine Aufmerksamkeit.");
  expect(api.changesReport).toHaveBeenCalledBefore(vi.mocked(api.guardScan));
  expect(api.serviceSetStartup).not.toHaveBeenCalled();
});

it("checks the finding again on click and uses the journaled service command", async () => {
  respond([]);
  vi.mocked(api.guardScan).mockResolvedValue(scan);
  render(<WhatChanged go={go} />);
  const button = await screen.findByRole("button", { name: "Erneut setzen" });
  expect(api.serviceSetStartup).not.toHaveBeenCalled();
  fireEvent.click(button);
  await waitFor(() => expect(api.guardAgain).toHaveBeenCalledWith(drift.id, drift.current));
  expect(api.guardScan).toHaveBeenCalledTimes(2);
});

it("refuses a stale action and remembers ignore only for this value", async () => {
  respond([]);
  vi.mocked(api.guardScan).mockResolvedValue(scan);
  vi.mocked(api.guardAgain).mockRejectedValueOnce("This setting changed again. Review the latest result.");
  render(<WhatChanged go={go} />);
  fireEvent.click(await screen.findByText("Erneut setzen"));
  await screen.findByText(/erneut geändert/);
  expect(api.serviceSetStartup).not.toHaveBeenCalled();
  fireEvent.click(await screen.findByText("Ignorieren"));
  cleanup();
  render(<WhatChanged go={go} />);
  const show = await screen.findByRole("button", { name: "Wieder anzeigen" });
  expect(show.parentElement?.textContent).toContain("1");
  expect(screen.queryByText("Erneut setzen")).toBeNull();
  fireEvent.click(show);
  expect(screen.getByText("Erneut setzen")).toBeTruthy();
  fireEvent.click(screen.getByText("Ignorieren"));
  cleanup();
  vi.mocked(api.guardScan).mockResolvedValue({ ...scan, findings: [
    { ...drift, current: { kind: "Service", value: "Automatic" } },
  ] });
  render(<WhatChanged go={go} />);
  await screen.findByText("Erneut setzen");
});

it("links returned apps to Debloater and separates read errors from findings", async () => {
  respond([]);
  vi.mocked(api.guardScan).mockResolvedValue({ appError: false, unreadable: [
    { name: "Disable Feedback Requests", tweak: "privacy:prv_feedback_never" },
  ], findings: [
    { id: "a", tool: "debloater", name: "News", status: "returned", current: ["News_2", false] },
  ] });
  render(<WhatChanged go={go} />);
  expect((await screen.findByText(/Prüfung nicht möglich/)).textContent).toContain("Feedback-Anfragen aus");
  expect(screen.queryByText("Erneut setzen")).toBeNull();
  fireEvent.click(await screen.findByRole("button", { name: "Bloatware entfernen" }));
  expect(go).toHaveBeenCalledWith("debloater", undefined);
});
