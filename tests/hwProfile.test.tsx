import React, { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({ hwProfile: vi.fn() }));
vi.mock("../src/api", () => ({ api }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
import { HwProfileStatus } from "../src/components/HwProfileStatus";
import { refreshHwProfile, useHwProfileState } from "../src/hooks/useHwProfile";

function deferred() {
  let resolve!: (value: unknown) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}
const profile = (name: string) => ({
  cpu: { name }, gpu: {}, ram: {}, storage: {}, warnings: [], tweakRisks: {},
  diagnostics: [{ component: "ram", reason: "accessDenied", source: "Win32_PhysicalMemory", detail: "Denied by provider" }],
});
function Consumer({ id }: { id: string }) {
  const { profile: data, updatedAt } = useHwProfileState();
  return <div data-testid={id}>{data?.cpu.name ?? "empty"}:{updatedAt ?? "never"}</div>;
}
afterEach(cleanup);

it("deduplicates scans, updates late subscribers and preserves the last profile on errors", async () => {
  const first = deferred();
  api.hwProfile.mockReturnValueOnce(first.promise);
  const view = render(<StrictMode><HwProfileStatus /><Consumer id="early" /></StrictMode>);
  await waitFor(() => expect(api.hwProfile).toHaveBeenCalledTimes(1));
  expect((screen.getByRole("button") as HTMLButtonElement).disabled).toBe(true);
  await act(async () => first.reject(new Error("offline")));
  expect(screen.getByRole("alert").textContent).toContain("hwProfileFailed");
  expect(screen.getByTestId("early").textContent).toBe("empty:never");

  api.hwProfile.mockResolvedValueOnce(profile("first"));
  fireEvent.click(screen.getByRole("button", { name: "hwProfileRefresh" }));
  await waitFor(() => expect(screen.getByTestId("early").textContent).toMatch(/^first:\d+$/));
  expect(screen.getByText("hwDiagComponent_ram: hwDiagReason_accessDenied")).toBeTruthy();
  expect(screen.getByText("Win32_PhysicalMemory")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();

  view.rerender(<StrictMode><HwProfileStatus /><Consumer id="early" /><Consumer id="late" /></StrictMode>);
  expect(screen.getByTestId("late").textContent).toBe(screen.getByTestId("early").textContent);
  expect(api.hwProfile).toHaveBeenCalledTimes(2);
  const next = deferred();
  api.hwProfile.mockReturnValueOnce(next.promise);
  let request!: Promise<void>;
  act(() => {
    request = refreshHwProfile();
    expect(refreshHwProfile()).toBe(request);
  });
  expect(screen.getByTestId("early").textContent).toMatch(/^first:/);
  await act(async () => { next.resolve(profile("second")); await request; });
  expect(screen.getByTestId("early").textContent).toMatch(/^second:/);
  expect(screen.getByTestId("late").textContent).toBe(screen.getByTestId("early").textContent);

  const saved = screen.getByTestId("early").textContent;
  api.hwProfile.mockResolvedValueOnce({ error: "backend failure" });
  await act(async () => { await refreshHwProfile(); });
  expect(screen.getByRole("alert").textContent).toContain("hwProfileStale");
  expect(screen.getByTestId("early").textContent).toBe(saved);
  view.unmount();
  const remounted = render(<><HwProfileStatus /><Consumer id="remounted" /></>);
  expect(screen.getByTestId("remounted").textContent).toBe(saved);
  expect(api.hwProfile).toHaveBeenCalledTimes(4);
  api.hwProfile.mockResolvedValueOnce(profile("recovered"));
  fireEvent.click(screen.getByRole("button", { name: "hwProfileRefresh" }));
  await waitFor(() => expect(screen.getByTestId("remounted").textContent).toMatch(/^recovered:/));
  expect(screen.queryByRole("alert")).toBeNull();

  const detached = deferred();
  api.hwProfile.mockReturnValueOnce(detached.promise);
  act(() => { request = refreshHwProfile(); });
  remounted.unmount();
  await act(async () => { detached.resolve(profile("finished while away")); await request; });
  render(<><HwProfileStatus /><Consumer id="returned" /></>);
  expect(screen.getByTestId("returned").textContent).toMatch(/^finished while away:/);
  expect(api.hwProfile).toHaveBeenCalledTimes(6);
});
