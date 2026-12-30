import React from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  securityScan: vi.fn(), hostsListAll: vi.fn(), enableScheduledTask: vi.fn(), disableScheduledTask: vi.fn(),
}));
vi.mock("../src/api", () => ({ api: mocks, fmtAge: () => "now" }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
import Security from "../src/pages/Security";
import { pendingOperations } from "../src/lib/pendingOperations";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(yes => { resolve = yes; });
  return { promise, resolve };
}
function scan(tasks: unknown = [{ TaskName: "Example", TaskPath: "\\Vendor\\", State: "Ready" }]) {
  return { time: "2026-11-17T00:00:00Z", fromCache: false, data: {
    defender: { RealTimeProtectionEnabled: true, MAPSReporting: 2 },
    autoruns: { tasks_nonms: tasks, startup_folder: [{ Name: "Start.vbs", FullName: "C:\\Startup\\Start.vbs" }] },
    unsigned_drivers: { items: [] }, hosts: { active: [], disabled: [] },
  } };
}
function row(name = "Example") {
  return within(screen.getByText(name).closest(".row") as HTMLElement);
}
beforeEach(() => {
  vi.resetAllMocks();
  mocks.securityScan.mockResolvedValue(scan());
  mocks.disableScheduledTask.mockResolvedValue("OK");
  mocks.enableScheduledTask.mockResolvedValue("OK");
});
afterEach(() => { cleanup(); expect(pendingOperations.getSnapshot()).toBe(0); });

it("keeps task controls locked until fresh state arrives and leaves disabled tasks visible", async () => {
  const refresh = deferred<ReturnType<typeof scan>>();
  mocks.securityScan.mockResolvedValueOnce(scan()).mockReturnValueOnce(refresh.promise);
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("Example");
  await act(async () => { fireEvent.click(row().getByRole("button", { name: "secDisable" })); });
  expect(mocks.disableScheduledTask).toHaveBeenCalledExactlyOnceWith("\\Vendor\\", "Example");
  expect(mocks.securityScan).toHaveBeenLastCalledWith(true);
  expect(row().getByRole("button")).toHaveProperty("disabled", true);
  expect(pendingOperations.getSnapshot()).toBe(1);
  await act(async () => { refresh.resolve(scan([{ TaskName: "Example", TaskPath: "\\Vendor\\", State: "Disabled" }])); });
  expect(row().getByText("secDisabled")).toBeTruthy();
  expect(row().getByRole("button", { name: "secEnable" })).toHaveProperty("disabled", false);
  expect(screen.getByRole("status").textContent).toContain("secDisabledAction2");
  expect(screen.queryByText("OK")).toBeNull();
});

it("keeps the old scan on refresh failure but does not present it as verified state", async () => {
  mocks.securityScan.mockResolvedValueOnce(scan()).mockRejectedValueOnce(new Error("provider offline"));
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("Example");
  await act(async () => { fireEvent.click(row().getByRole("button", { name: "secDisable" })); });
  expect(screen.getAllByRole("alert").map(item => item.textContent).join(" ")).toContain("secTaskRefreshFailed");
  expect(screen.getAllByRole("alert").map(item => item.textContent).join(" ")).toContain("provider offline");
  expect(screen.queryByRole("status")).toBeNull();
  expect(row().getByRole("button")).toHaveProperty("disabled", true);
});

it("does not report success when readback contradicts the requested state", async () => {
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("Example");
  await act(async () => { fireEvent.click(row().getByRole("button", { name: "secDisable" })); });
  expect(screen.getByRole("alert").textContent).toContain("secTaskRefreshFailed");
  expect(row().getByText("secEnabled")).toBeTruthy();
  expect(screen.queryByRole("status")).toBeNull();
});

it("surfaces a refused change without pretending to update or remove the task", async () => {
  mocks.disableScheduledTask.mockRejectedValue(new Error("access denied"));
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("Example");
  await act(async () => { fireEvent.click(row().getByRole("button", { name: "secDisable" })); });
  expect(screen.getByRole("alert").textContent).toContain("\\Vendor\\Example: Error: access denied");
  expect(row().getByText("secEnabled")).toBeTruthy();
  expect(mocks.securityScan).toHaveBeenCalledTimes(1);
});

it("enables exactly the selected task path when two tasks have the same name", async () => {
  const tasks = [
    { TaskName: "Duplicate", TaskPath: "\\One\\", State: "Disabled" },
    { TaskName: "Duplicate", TaskPath: "\\Two\\", State: "Disabled" },
  ];
  mocks.securityScan.mockResolvedValueOnce(scan(tasks))
    .mockResolvedValueOnce(scan([tasks[0], { ...tasks[1], State: "Ready" }]));
  const go = vi.fn();
  render(<Security mode="expert" admin go={go} />);
  await screen.findAllByText("Duplicate");
  const selected = () => within(screen.getByText("\\Two\\").closest(".row") as HTMLElement);
  await act(async () => { fireEvent.click(selected().getByRole("button", { name: "secEnable" })); });
  expect(mocks.enableScheduledTask).toHaveBeenCalledExactlyOnceWith("\\Two\\", "Duplicate");
  expect(selected().getByText("secEnabled")).toBeTruthy();
  expect(within(screen.getByText("\\One\\").closest(".row") as HTMLElement).getByText("secDisabled")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "secOpenStartup" }));
  expect(go).toHaveBeenCalledExactlyOnceWith("startup");
  expect(mocks.disableScheduledTask).not.toHaveBeenCalled();
});

it("shows a failed task query rather than claiming there are no autoruns", async () => {
  mocks.securityScan.mockResolvedValue(scan({ error: "Task Scheduler access denied" }));
  render(<Security mode="expert" admin go={vi.fn()} />);
  expect((await screen.findByRole("alert")).textContent).toContain("Task Scheduler access denied");
  expect(screen.queryByText(/secNoAutoruns/)).toBeNull();
});

it("does not treat an unknown task state as enabled or offer a guessed toggle", async () => {
  mocks.securityScan.mockResolvedValue(scan([{ TaskName: "Example", TaskPath: "\\Vendor\\", State: "Unknown" }]));
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("Example");
  expect(row().queryByText("secEnabled")).toBeNull();
  expect(row().getByRole("button")).toHaveProperty("disabled", true);
});

it("keeps failed protection and driver reads unknown while displaying readable firewall profiles", async () => {
  mocks.securityScan.mockResolvedValueOnce({ data: {
    defender: { error: "unavailable" }, firewall: { Name: "Private", Enabled: false },
    unsigned_drivers: { error: "offline" },
  } });
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("secRealTime");
  expect(row("secRealTime").getByRole("button")).toHaveProperty("disabled", true);
  expect(row("secCloud").getByRole("button")).toHaveProperty("disabled", true);
  expect(row("secFwPrivate").getByText(/secOff/)).toBeTruthy();
  expect(row("secFwDomain").queryByText(/secOff|secOn/)).toBeNull();
  expect(screen.queryByText(/secNoSuspiciousDrivers/)).toBeNull();
  fireEvent.click(screen.getAllByText(/secRefresh/)[0]);
  await screen.findByText(/secNoSuspiciousDrivers/);
  expect(mocks.securityScan).toHaveBeenLastCalledWith(true);
  expect(row("secRealTime").getByRole("button")).toHaveProperty("disabled", false);
});

it("does not interpret missing cloud preferences or firewall errors as off", async () => {
  mocks.securityScan.mockResolvedValueOnce({ data: {
    defender: { RealTimeProtectionEnabled: false, MAPSReporting: null }, firewall: { error: "offline" },
  } });
  render(<Security mode="expert" admin go={vi.fn()} />);
  await screen.findByText("secCloud");
  expect(row("secCloud").getByRole("button")).toHaveProperty("disabled", true);
  expect(row("secRealTime").getByRole("button")).toHaveProperty("disabled", false);
  expect(screen.getAllByText(/secOff/)).toHaveLength(1);
  expect(screen.queryByText(/secNoSuspiciousDrivers/)).toBeNull();
});

it("blocks both hosts bulk actions without elevation even with selected entries", async () => {
  mocks.hostsListAll.mockResolvedValue({ active: ["127.0.0.1 test"], disabled: ["127.0.0.1 test2"], document: "", revision: "a" });
  render(<Security mode="expert" admin={false} go={vi.fn()} />);
  fireEvent.click(await screen.findByText("secHostsManage"));
  fireEvent.click(await screen.findByText("secHostsAll"));
  expect(screen.getByText(/secHostsDisable \(1\)/)).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByText(/secHostsDisabledTab/));
  fireEvent.click(screen.getByText("secHostsAll"));
  expect(screen.getByText(/secHostsEnable \(1\)/)).toHaveProperty("disabled", true);
});

it("clears the hosts selection when reloading the list", async () => {
  const doc = { active: ["127.0.0.1 test"], disabled: [], document: "", revision: "a" };
  mocks.hostsListAll.mockResolvedValueOnce(doc).mockResolvedValueOnce({ ...doc, active: ["127.0.0.1 other"] });
  render(<Security mode="expert" admin go={vi.fn()} />);
  fireEvent.click(await screen.findByText("secHostsManage"));
  fireEvent.click(await screen.findByText("secHostsAll"));
  expect(screen.getByText(/secHostsDisable \(1\)/)).toBeTruthy();
  fireEvent.click(screen.getByTitle("secRefresh"));
  await screen.findByText("127.0.0.1 other");
  expect(screen.queryByText(/secHostsDisable \(1\)/)).toBeNull();
});
