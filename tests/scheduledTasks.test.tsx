import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import ScheduledTasks from "../src/pages/ScheduledTasks";

vi.mock("../src/api", () => ({ api: { schedTasksList: vi.fn(), schedTaskToggle: vi.fn() } }));
const task = (name: string, enabled: boolean, isBloat = true) => ({
  path: "\\Microsoft\\Windows\\Test\\", name, state: "", enabled, isBloat, reason: "", origin: "windows",
});
const respond = (...tasks: ReturnType<typeof task>[]) =>
  vi.mocked(api.schedTasksList).mockResolvedValue({ tasks, bloatCount: tasks.filter(x => x.isBloat).length });
const bulk = () => screen.findByRole("button", { name: /⛔/ }) as Promise<HTMLButtonElement>;
const confirm = vi.fn();

beforeEach(() => { vi.resetAllMocks(); confirm.mockReturnValue(true); vi.stubGlobal("confirm", confirm); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it("disables only active bloat tasks and keeps going after a failure", async () => {
  respond(task("Denied", true), task("Off", false), task("Active", true), task("Useful", true, false));
  vi.mocked(api.schedTaskToggle).mockRejectedValueOnce(new Error("access denied")).mockResolvedValue({});
  render(<ScheduledTasks admin />);
  fireEvent.click(await bulk());
  await screen.findByText(/Denied: .*access denied/);
  expect(vi.mocked(api.schedTaskToggle).mock.calls.map(c => [c[1], c[2]])).toEqual([["Denied", false], ["Active", false]]);
  await waitFor(async () => expect((await bulk()).disabled).toBe(false));
});

it("changes nothing when the confirmation is declined", async () => {
  confirm.mockReturnValue(false);
  respond(task("Active", true));
  render(<ScheduledTasks admin />);
  fireEvent.click(await bulk());
  expect(confirm.mock.calls[0][0]).toContain("- Active");
  expect(api.schedTaskToggle).not.toHaveBeenCalled();
});

it("disables the button when no bloat task is active", async () => {
  respond(task("Off", false), task("Useful", true, false));
  render(<ScheduledTasks admin />);
  expect((await bulk()).disabled).toBe(true);
});