import React from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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
  fireEvent.click(await screen.findByRole("button", { name: /neu starten.*Fax/ }));
  await waitFor(() => expect(screen.getAllByText(/BITS.*Fax/).length).toBeGreaterThan(0));
});

it("reveals and highlights a targeted service outside the current search and tab", async () => {
  vi.stubGlobal("CSS", { escape: (s: string) => s });
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => setTimeout(fn, 0));
  vi.stubGlobal("cancelAnimationFrame", clearTimeout);
  const scroll = vi.fn();
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = scroll;
  try {
    respond({ ...service("Target", "Manual"), isBloat: false });
    const view = render(<ServicesManager admin />);
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "other" } });
    view.rerender(<ServicesManager admin focusId="Target" />);
    const row = (await screen.findByText("Target")).closest("tr")!;
    await waitFor(() => expect(row.classList.contains("feature-focus")).toBe(true));
    expect(scroll).toHaveBeenCalled();
  } finally { Element.prototype.scrollIntoView = original; }
});

it("confirms hidden services by name and excludes protected and disabled entries", async () => {
  respond(service("Visible", "Manual"), service("HiddenSvc", "Manual"),
    { ...service("ProtectedSvc", "Manual"), protected: true }, service("OffSvc", "Disabled"));
  vi.mocked(window.confirm).mockReturnValueOnce(false);
  render(<ServicesManager admin />);
  await screen.findByText("Visible");
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Visible" } });
  fireEvent.click(await bulk());
  const message = vi.mocked(window.confirm).mock.calls[0][0];
  expect(message).toContain("Visible");
  expect(message).toContain("HiddenSvc");
  expect(message).not.toMatch(/ProtectedSvc|OffSvc/);
  expect(api.serviceSetStartup).not.toHaveBeenCalled();
});

it("hides counts and empty results on read failure until retry succeeds", async () => {
  respond(service("Example", "Manual"));
  vi.mocked(api.servicesList).mockResolvedValueOnce({ error: "read failed" });
  const { container } = render(<ServicesManager admin />);
  await screen.findByRole("alert");
  expect(container.querySelector("table")).toBeNull();
  expect([...container.querySelectorAll(".stat-val")].map(el => el.textContent)).toEqual(Array(5).fill("—"));
  fireEvent.click(within(screen.getByRole("alert")).getByRole("button"));
  await screen.findByText("Example");
  expect(container.querySelector(".stat-val")?.textContent).toBe("1");
});
