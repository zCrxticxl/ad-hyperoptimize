import React from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { OptCard } from "../src/components/OptCard";
import type { HealthItem } from "../src/lib/health";

vi.mock("../src/hooks/useBroker", () => ({
  useBroker: () => ({ connected: false }),
}));
vi.mock("../src/hooks/useHwProfile", () => ({
  useHwProfile: () => ({ tweakRisks: {} }),
  useTweakRisk: () => undefined,
}));

it("shows the German effect, use case and manual confirmation for the UTC setting", () => {
  const item: HealthItem = {
    id: "rtc_utc", name: "RTC in UTC", description: "Use UTC for the hardware clock.",
    benefit: "Windows treats the hardware clock as UTC instead of local time. Your selected time zone stays the same.",
    when: "Useful for dual boot if the other operating system also uses UTC and the clock jumps when you switch systems.",
    risk: "Low", requiresAdmin: true, canUndo: false, status: "not_applied", statusSource: "live",
    evidence: "configuration", purpose: "comfort", group: "advanced", reboot: "restart",
    diagnosis: "available", reason: "", oneClick: false, oneClickCandidate: false, oneClickBlocked: null,
  };
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  render(<OptCard item={item} admin />);
  expect(screen.getByText("Hardware-Uhr als UTC behandeln")).toBeTruthy();
  expect(screen.getByText(/Windows liest die Hardware-Uhr als UTC statt als Ortszeit/)).toBeTruthy();
  expect(screen.getByText("Optional")).toBeTruthy();
  expect(screen.getByText("Einstellung")).toBeTruthy();
  expect(screen.getByText("Neustart nötig")).toBeTruthy();
  expect(screen.queryByText("Keine Hardware-Warnung")).toBeNull();
  fireEvent.click(screen.getByRole("button", { expanded: false }));
  expect(screen.getByText(/Sinnvoll bei Dual-Boot/)).toBeTruthy();
  fireEvent.click(screen.getByRole("switch", { name: "Hardware-Uhr als UTC behandeln" }));
  expect(confirm).toHaveBeenCalledWith("Diese Änderung jetzt anwenden?");
});
