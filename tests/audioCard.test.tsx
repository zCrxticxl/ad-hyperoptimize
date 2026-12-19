import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import { AudioCard } from "../src/components/diag/AudioCard";
import type { PlaybackDevice } from "../src/lib/gameDiagnostics";

vi.mock("../src/api", () => ({ api: { audioCheck: vi.fn(), audioSetEnabled: vi.fn() } }));
afterEach(() => { cleanup(); vi.resetAllMocks(); vi.restoreAllMocks(); });

const headset: PlaybackDevice = {
  id: "render-a", name: "Kopfhörer", interface: "HyperX", enabled: true,
  sampleRate: 48000, bits: 24, channels: 2, hints: [],
};
const monitor = { ...headset, id: "render-b", interface: "HDMI" };

it("keeps the confirmed disabled endpoint available and turns the same endpoint back on", async () => {
  const devices = [{ ...headset }, { ...monitor }];
  vi.mocked(api.audioCheck).mockImplementation(async () => ({ devices: devices.map(d => ({ ...d })) }));
  vi.mocked(api.audioSetEnabled).mockImplementation(async (id, on) => {
    devices.find(d => d.id === id)!.enabled = on;
  });
  const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  render(<AudioCard />);
  const second = await screen.findByRole("switch", { name: /HDMI/ });
  fireEvent.click(second);
  expect(api.audioSetEnabled).not.toHaveBeenCalled();
  fireEvent.click(second);
  await waitFor(() => expect(second.getAttribute("aria-checked")).toBe("false"));
  expect(screen.getByRole("switch", { name: /HyperX/ }).getAttribute("aria-checked")).toBe("true");
  fireEvent.click(second);
  await waitFor(() => expect(second.getAttribute("aria-checked")).toBe("true"));
  expect(api.audioSetEnabled).toHaveBeenNthCalledWith(1, monitor.id, false);
  expect(api.audioSetEnabled).toHaveBeenNthCalledWith(2, monitor.id, true);
  expect(confirm).toHaveBeenCalledTimes(2);
});

it("shows a Windows refusal and leaves the switch at the re-read state", async () => {
  vi.mocked(api.audioCheck).mockResolvedValue({ devices: [{ ...headset, enabled: false }] });
  vi.mocked(api.audioSetEnabled).mockRejectedValue(new Error("Device disconnected"));
  render(<AudioCard />);
  const control = await screen.findByRole("switch");
  fireEvent.click(control);
  expect((await screen.findByRole("alert")).textContent).toContain("Device disconnected");
  await waitFor(() => expect(control.hasAttribute("disabled")).toBe(false));
  expect(control.getAttribute("aria-checked")).toBe("false");
  expect(api.audioCheck).toHaveBeenCalledTimes(2);
});
