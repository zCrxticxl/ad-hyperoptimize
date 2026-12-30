import React from "react";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
import { api } from "../src/api";
import { pendingOperations } from "../src/lib/pendingOperations";
import { activityLog, logInvocation, mergeProcesses } from "../src/lib/activityLog";
import { ActivityLog } from "../src/components/ActivityLog";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
beforeEach(() => { vi.resetAllMocks(); activityLog.clear(); });
afterEach(() => { cleanup(); vi.useRealTimers(); });

it("tracks concurrent calls without changing results, arguments or pending-operation policy", async () => {
  const first = deferred<unknown>(), second = deferred<unknown>();
  mocks.invoke.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
  const read = api.diskDrives();
  expect(pendingOperations.getSnapshot()).toBe(0);
  const action = api.schedTaskToggle("\\Example\\", "Task", false);
  expect(pendingOperations.getSnapshot()).toBe(1);
  expect(mocks.invoke).toHaveBeenLastCalledWith("cmd_schedtask_toggle", { path: "\\Example\\", name: "Task", enable: false });
  const ids = activityLog.getSnapshot().map(entry => entry.id);
  expect(new Set(ids).size).toBe(2);
  const result = { error: "provider failed" };
  first.resolve(result);
  expect(await read).toBe(result);
  const error = new Error("access denied");
  second.reject(error);
  await expect(action).rejects.toBe(error);
  expect(activityLog.getSnapshot().map(entry => entry.status)).toEqual(["reportedIssues", "rejected"]);
  expect(pendingOperations.getSnapshot()).toBe(0);
});

it("bounds retention, omits sensitive fields and does not resurrect cleared calls", async () => {
  const args = { token: "private", csv: "raw data", id: "visible" };
  await logInvocation("example", args, async () => null);
  expect(activityLog.getSnapshot()[0].details).toContain("visible");
  expect(activityLog.getSnapshot()[0].details).not.toContain("private");
  expect(args.token).toBe("private");
  const circular: Record<string, unknown> = {}; circular.self = circular;
  expect(await logInvocation("cyclic", circular, async () => 42)).toBe(42);
  const pending = deferred<void>();
  const call = logInvocation("cleared", {}, () => pending.promise);
  activityLog.clear(); pending.resolve(); await call;
  expect(activityLog.getSnapshot()).toEqual([]);
  for (let i = 0; i < 205; i++) await logInvocation(`cmd_${i}`, null, async () => null);
  expect(activityLog.getSnapshot()).toHaveLength(200);
  expect(activityLog.getSnapshot()[0].command).toBe("cmd_5");
});

it("updates matching process events and ignores snapshots predating Clear", () => {
  const process = { id: "process-1-1", startedAt: Date.now() + 1, command: "powercfg.exe\narg[0]: /list", source: "local" as const, status: "running" as const };
  mergeProcesses({ local: [process], helper: [] });
  mergeProcesses({ local: [{ ...process, status: "exited", exitCode: 0 }], helper: [] });
  expect(activityLog.getSnapshot()).toHaveLength(1);
  expect(activityLog.getSnapshot()[0].exitCode).toBe(0);
  activityLog.clear();
  mergeProcesses({ local: [{ ...process, startedAt: Date.now() - 1 }], helper: [] });
  expect(activityLog.getSnapshot()).toEqual([]);
});

it("does not leave evicted processes running forever or mistake a busy helper for eviction", () => {
  const process = { id: "process-evicted", startedAt: Date.now() + 1, command: "example.exe", source: "local" as const, status: "running" as const };
  mergeProcesses({ local: [process], helper: [{ ...process, id: "helper-busy" }] });
  mergeProcesses({ local: [], helper: null });
  expect(activityLog.getSnapshot().find(entry => entry.id === "process-evicted")?.status).toBe("unavailable");
  expect(activityLog.getSnapshot().find(entry => entry.id === "helper-busy")?.status).toBe("running");
  mergeProcesses({ local: [], helper: [] });
  expect(activityLog.getSnapshot().find(entry => entry.id === "helper-busy")?.status).toBe("unavailable");
});

it("toggles without dispatching actions and shows exact process details after opt-in", async () => {
  mocks.invoke.mockImplementation((command: string) => {
    if (command === "cmd_activity_snapshot") return Promise.resolve({
      local: [{ id: "process-test", startedAt: Date.now() + 1, command: "powershell.exe\narg[0]: Get-ScheduledTask", status: "exited", pid: 123, exitCode: 0, durationMs: 12 }],
      helper: [],
    });
    return Promise.resolve();
  });
  render(<ActivityLog />);
  expect(screen.queryByRole("region")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /activityTitle/ }));
  expect(mocks.invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("checkbox"));
  await screen.findByText("powershell.exe");
  expect(screen.getByText(/arg\[0\]: Get-ScheduledTask/)).toBeTruthy();
  expect(screen.getByText(/PID 123/)).toBeTruthy();
  expect(activityLog.getSnapshot().every(entry => !entry.command.includes("cmd_activity_"))).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "close" }));
  expect(screen.queryByRole("region")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /activityTitle/ }));
  expect(screen.getByText("powershell.exe")).toBeTruthy();
  fireEvent.click(screen.getByRole("checkbox"));
  await waitFor(() => expect(screen.queryByText("powershell.exe")).toBeNull());
  expect(mocks.invoke).toHaveBeenLastCalledWith("cmd_activity_configure", { enabled: false });
});

it("does not merge or poll after the log component unmounts", async () => {
  vi.useFakeTimers();
  const snapshot = deferred<{ local: []; helper: [] }>();
  mocks.invoke.mockImplementation((command: string) => command === "cmd_activity_snapshot" ? snapshot.promise : Promise.resolve());
  const view = render(<ActivityLog />);
  fireEvent.click(screen.getByRole("button", { name: /activityTitle/ }));
  await act(async () => { fireEvent.click(screen.getByRole("checkbox")); });
  view.unmount();
  await act(async () => { snapshot.resolve({ local: [], helper: [] }); });
  await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
  expect(mocks.invoke.mock.calls.filter(([command]) => command === "cmd_activity_snapshot")).toHaveLength(1);
});

it("labels common commands and keeps raw names searchable and visible in details", async () => {
  await logInvocation("cmd_analyze", null, async () => null);
  await logInvocation("cmd_unknown", null, async () => null);
  render(<ActivityLog />);
  fireEvent.click(screen.getByRole("button", { name: /activityTitle/ }));
  expect(screen.getByText("cmd_unknown", { selector: ".activity-command" })).toBeTruthy();
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "cmd_analyze" } });
  expect(screen.getByText("logSystem")).toBeTruthy();
  expect(screen.getByText("cmd_analyze", { selector: "pre" })).toBeTruthy();
});
