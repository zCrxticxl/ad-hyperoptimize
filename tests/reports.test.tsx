import React from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import Reports from "../src/pages/Reports";
import { api } from "../src/api";

vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key }) }));
vi.mock("../src/components/RecoveryTimeline", () => ({ RecoveryTimeline: () => null }));
vi.mock("../src/api", () => ({ api: { componentHealth: vi.fn(), eventLogs: vi.fn() } }));
afterEach(() => { cleanup(); vi.resetAllMocks(); });

it.each([
  ["componentHealth", "repCheckComponentStore", { dism_check: { error: "access denied" } }],
  ["eventLogs", "repAnalyzeEventLogs", { bsod: { error: "access denied" }, minidumps: [] }],
] as const)("retries section and transport failures for %s", async (method, key, partial) => {
  const load = vi.mocked(api[method]).mockResolvedValueOnce(partial).mockRejectedValueOnce("offline").mockResolvedValueOnce([]);
  render(<Reports />);
  const button = screen.getByRole("button", { name: key });
  const card = within(button.closest(".card") as HTMLElement);
  fireEvent.click(button);
  expect((button as HTMLButtonElement).disabled).toBe(true);
  expect((await card.findByRole("alert")).textContent).toContain("access denied");
  expect(button.parentElement?.querySelector("details")?.open).toBe(false);
  fireEvent.click(button);
  expect((await card.findByRole("alert")).textContent).toContain("offline");
  fireEvent.click(button);
  await card.findByRole("button", { name: key });
  expect(card.queryByRole("alert")).toBeNull();
  expect(load).toHaveBeenCalledTimes(3);
});
