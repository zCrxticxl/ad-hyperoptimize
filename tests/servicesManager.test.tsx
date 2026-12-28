import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import ServicesManager from "../src/pages/ServicesManager";

vi.mock("../src/api", () => ({ api: { servicesList: vi.fn(), serviceSetStartup: vi.fn(), serviceControl: vi.fn() } }));
const service = (name: string, startType: string) => ({
  name, protected: false, displayName: name, status: "Running", startType, description: "", isBloat: true, bloatReason: "", origin: "windows",
});
const respond = (...services: ReturnType<typeof service>[]) => vi.mocked(api.servicesList).mockResolvedValue({ services });
const bulk = () => screen.findByRole("button", { name: /⛔/ }) as Promise<HTMLButtonElement>;

beforeEach(() => { vi.clearAllMocks(); vi.stubGlobal("confirm", vi.fn(() => true)); vi.mocked(api.serviceSetStartup).mockResolvedValue({} as never); });
afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it("leaves services without Microsoft guidance out of the bulk action", async () => {
  respond(service("WMPNetworkSvc", "Manual"), service("WSAIFabricSvc", "Automatic"), service("whesvc", "Automatic"), service("wuqisvc", "Manual"));
  render(<ServicesManager admin />);
  await screen.findByText("whesvc");
  fireEvent.click(await bulk());
  await waitFor(() => expect(api.servicesList).toHaveBeenCalledTimes(2));
  expect(vi.mocked(api.serviceSetStartup).mock.calls).toEqual([["WMPNetworkSvc", "Disabled"]]);
});

it("disables the bulk button when nothing is left for it", async () => {
  respond(service("whesvc", "Automatic"), service("DiagTrack", "Disabled"));
  render(<ServicesManager admin />);
  await screen.findByText("whesvc");
  expect((await bulk()).disabled).toBe(true);
});

it("disables both stop and restart for protected services", async () => {
  respond({ ...service("WinDefend", "Automatic"), protected: true });
  render(<ServicesManager admin />);
  const row = (await screen.findByText("WinDefend")).closest("tr")!;
  expect([...row.querySelectorAll("button")].map(b => b.disabled)).toEqual([true, true]);
});

it("names the protected dependent when restart is refused", async () => {
  respond(service("Fax", "Manual"));
  vi.mocked(api.serviceControl).mockRejectedValueOnce("The protected service BITS depends on Fax and would also stop.");
  render(<ServicesManager admin />);
  fireEvent.click(await screen.findByTitle("↺"));
  await waitFor(() => expect(screen.getAllByText(/BITS.*Fax/).length).toBeGreaterThan(0));
});
