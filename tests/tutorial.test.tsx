import React from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Tutorial } from "../src/components/Tutorial";

const storageKey = "ui.tutorial.v1";
const go = vi.fn();
const setMode = vi.fn();
const onClose = vi.fn();
function view(open = true, busy = false, mode: "beginner" | "expert" = "expert") {
  return <Tutorial open={open} busy={busy} mode={mode} go={go} setMode={setMode} onClose={onClose} />;
}
const choose = (id: string) => fireEvent.change(screen.getByRole("combobox"), { target: { value: id } });

beforeEach(() => {
  localStorage.removeItem(storageKey);
  vi.clearAllMocks();
  Element.prototype.scrollIntoView = vi.fn();
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("saves manual completion separately from skipped steps and resumes after remount", () => {
  const mounted = render(view());
  fireEvent.click(screen.getByRole("button", { name: "Als erledigt markieren" }));
  expect(screen.getByRole("combobox")).toHaveProperty("value", "recovery");
  expect(onClose).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Überspringen" }));
  expect(screen.getByText("1 erledigt · 1 übersprungen · 12 Schritte")).toBeTruthy();
  expect(go).not.toHaveBeenCalled();
  expect(setMode).not.toHaveBeenCalled();
  mounted.unmount();
  render(view());
  expect(screen.getByRole("combobox")).toHaveProperty("value", "optimize");
  expect(screen.getByRole("progressbar")).toHaveProperty("value", 2);
  fireEvent.click(screen.getByRole("button", { name: "Checkliste zurücksetzen" }));
  expect(screen.getByRole("combobox")).toHaveProperty("value", "scan");
  expect(JSON.parse(localStorage.getItem(storageKey)!)).toEqual({ current: "scan", statuses: {} });
});

it("closes after marking the final step done and keeps the saved completion", () => {
  render(view());
  choose("verify");
  fireEvent.click(screen.getByRole("button", { name: "Als erledigt markieren" }));
  expect(onClose).toHaveBeenCalledExactlyOnceWith();
  expect(JSON.parse(localStorage.getItem(storageKey)!)).toEqual({
    current: "verify", statuses: { verify: "done" },
  });
});

it("keeps the selected step when hidden and does not count opening a tool as completion", () => {
  const mounted = render(view());
  choose("startup");
  const before = localStorage.getItem(storageKey);
  fireEvent.click(screen.getByRole("button", { name: /Autostart.*→/ }));
  expect(go).toHaveBeenCalledExactlyOnceWith("startup");
  expect(localStorage.getItem(storageKey)).toBe(before);
  mounted.rerender(view(false));
  expect(screen.queryByRole("region")).toBeNull();
  mounted.rerender(view());
  expect(screen.getByRole("combobox")).toHaveProperty("value", "startup");
});

it("respects pending work and expert-only routes without switching mode implicitly", () => {
  const mounted = render(view(true, false, "beginner"));
  choose("timer");
  const tool = screen.getByRole("button", { name: /→/ });
  expect(tool).toHaveProperty("disabled", true);
  fireEvent.click(tool);
  expect(go).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Zum Expertenmodus wechseln" }));
  expect(setMode).toHaveBeenCalledExactlyOnceWith("expert");
  mounted.rerender(view(true, true));
  expect(screen.getByRole("button", { name: /→/ })).toHaveProperty("disabled", true);
  mounted.rerender(view());
  fireEvent.click(screen.getByRole("button", { name: /→/ }));
  expect(go).toHaveBeenCalledExactlyOnceWith("perftweaks");
});

it("ignores unknown stored step IDs and invalid statuses", () => {
  localStorage.setItem(storageKey, JSON.stringify({
    current: "unknown-tool", statuses: { expert: "done", recovery: "done", scan: "failed", unknown: "done" },
  }));
  render(view());
  expect(screen.getByRole("combobox")).toHaveProperty("value", "scan");
  expect(screen.getByRole("progressbar")).toHaveProperty("value", 1);
});

it("discloses storage failures while keeping the checklist usable in memory", () => {
  localStorage.setItem(storageKey, "{invalid");
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  render(view());
  expect(screen.getByRole("alert").textContent).toContain("nicht geladen oder gespeichert");
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => { throw new Error("quota"); });
  fireEvent.click(screen.getByRole("button", { name: "Als erledigt markieren" }));
  expect(screen.getByRole("combobox")).toHaveProperty("value", "recovery");
  expect(screen.getByRole("progressbar")).toHaveProperty("value", 1);
  expect(errors).toHaveBeenCalledTimes(2);
});
