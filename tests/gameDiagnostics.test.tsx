import React from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import { OverlayCard } from "../src/components/diag/OverlayCard";
import { IntegrationCards } from "../src/components/diag/IntegrationCards";
import { groupCrashes, type OverlaySample } from "../src/lib/gameDiagnostics";

vi.mock("../src/api", () => ({ api: { gameWindows: vi.fn(), inspectGame: vi.fn(), openWindowsSettings: vi.fn(), vulkanLayers: vi.fn() } }));
afterEach(() => { cleanup(); vi.clearAllMocks(); });

it("summarizes the Vulkan registrations without losing mixed states or individual manifest paths", async () => {
  const layers = [
    { scope: "HKLM", view: "Registry64", manifest: "D:\\Steam\\SteamOverlayVulkanLayer64.json", enabled: true },
    { scope: "HKCU", view: "Registry32", manifest: "D:\\Steam\\SteamOverlayVulkanLayer.json", enabled: false },
    { scope: "HKCU", view: "Registry64", manifest: "D:\\Other\\vendor-layer.json", enabled: null },
  ];
  vi.mocked(api.vulkanLayers).mockResolvedValue({ layers, options: [] });
  render(<IntegrationCards />);
  fireEvent.click(screen.getByRole("button", { name: "Layer prüfen" }));
  const name = await screen.findByText("Steam Overlay", { exact: true });
  const group = name.closest("details")!;
  const summary = name.closest("summary")!;
  expect(group.open).toBe(false);
  expect(summary.textContent).toContain("Unterschiedlich");
  expect(summary.textContent).not.toContain("D:\\");
  fireEvent.click(summary);
  expect(group.open).toBe(true);
  for (const layer of layers.slice(0, 2)) expect(within(group).getByText(layer.manifest)).toBeTruthy();
  expect(within(group).getByText("Systemweit · 64 Bit · Aktiv")).toBeTruthy();
  expect(within(group).getByText("Benutzerkonto · 32 Bit · Inaktiv")).toBeTruthy();
  expect(screen.getByText("vendor-layer.json").closest("summary")!.textContent).toContain("Unbekannt");
});

it("discards a late sample once the user stops watching", async () => {
  vi.mocked(api.gameWindows).mockResolvedValue({ windows: [{ name: "TestGame", pid: 42, started: "111" }] });
  let resolve!: (sample: OverlaySample) => void;
  vi.mocked(api.inspectGame).mockReturnValue(new Promise(r => { resolve = r; }));
  render(<OverlayCard />);
  fireEvent.click(screen.getByText("Fenster laden"));
  await screen.findByText("TestGame (42)");
  fireEvent.click(screen.getByText("Beobachten"));
  expect(api.inspectGame).toHaveBeenCalledWith(42, "111");
  fireEvent.click(screen.getByText("Stoppen"));
  await act(async () => resolve({ overlays: { "test.dll": "Test" }, moduleError: null, listed: false, listError: null, foreground: true, gameMode: true }));
  expect(screen.queryByText("test.dll")).toBeNull();
});

it("groups recurrent Windows errors by app, module and code and retains the latest message", () => {
  const first = { provider: "Application Error", id: 1000, app: "game.exe", module: "test.dll", code: "123", detail: "first", time: "2026-01-01T10:00:00Z", kind: "appCrash" };
  const latest = { ...first, detail: "last", time: "2026-01-01T11:00:00Z" };
  const other = { ...first, module: "other.dll" };
  expect(groupCrashes([latest, other, first])).toEqual([{ event: latest, count: 2 }, { event: other, count: 1 }]);
  const hardware = { ...first, app: null, module: null, code: null, provider: "WHEA", id: 18 };
  expect(groupCrashes([hardware, { ...hardware, detail: "different device" }])).toHaveLength(2);
});
