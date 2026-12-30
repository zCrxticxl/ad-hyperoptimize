import React from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import Debloater from "../src/pages/Debloater";

vi.mock("../src/api", () => ({ api: {
  debloaterUwpList: vi.fn(), debloaterTweaksList: vi.fn(), debloaterRemoveUwp: vi.fn(), debloaterRemoveProvisioned: vi.fn(),
} }));

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.debloaterTweaksList).mockResolvedValue({ tweaks: [] });
  vi.mocked(api.debloaterUwpList).mockResolvedValue({ apps: [
    { Name: "Clipchamp.Clipchamp", PackageFullName: "Clipchamp.Clipchamp_1", provisioned: true, recommended: true },
    { Name: "Microsoft.Windows.DevHome", PackageFullName: "Microsoft.Windows.DevHome_1", provisioned: true, recommended: true },
  ] });
  vi.mocked(api.debloaterRemoveUwp).mockResolvedValue("Removed");
  vi.mocked(api.debloaterRemoveProvisioned).mockResolvedValue("Provisioned package already removed");
});
afterEach(cleanup);

const removeAll = async () => {
  const { container } = render(<Debloater admin />);
  for (const box of await screen.findAllByRole("checkbox")) fireEvent.click(box);
  fireEvent.click(screen.getByRole("button", { name: /🗑/ }));
  fireEvent.click(container.querySelector("button.btn.danger")!);
};

it("counts removed apps without an error", async () => {
  await removeAll();
  expect((await screen.findByRole("status")).textContent).toMatch(/^✔ .*: 2$/);
  expect(document.querySelector("details")).toBeNull();
});

it("names a failed app calmly and keeps the short reason in the details", async () => {
  vi.mocked(api.debloaterRemoveUwp).mockRejectedValueOnce(
    "Zugriff verweigert\r\nIn Zeile:7 Zeichen:10\r\n+ } else { throw 'x' }\r\n+ ~~~~\r\n    + CategoryInfo : OperationStopped");
  await removeAll();
  const status = await screen.findByRole("status");
  expect(status.textContent).toMatch(/: 1/);
  expect(status.querySelector("details")!.open).toBe(false);
  expect(status.querySelector("details div")!.textContent).toBe("Microsoft Clipchamp: Zugriff verweigert");
  expect(status.innerHTML).not.toContain("--red");
});
it("requires a fresh confirmation after adding a package with a different removal scope", async () => {
  vi.mocked(api.debloaterUwpList).mockResolvedValue({ apps: [
    { Name: "Clipchamp.Clipchamp", PackageFullName: "clip", provisioned: false },
    { Name: "Microsoft.Windows.DevHome", PackageFullName: null, provisioned: true },
  ] });
  const { container } = render(<Debloater admin />);
  const [first, second] = await screen.findAllByRole("checkbox");
  fireEvent.click(first);
  fireEvent.click(screen.getByRole("button", { name: /🗑/ }));
  fireEvent.click(second);
  fireEvent.click(screen.getByRole("button", { name: /🗑/ }));
  expect(api.debloaterRemoveUwp).not.toHaveBeenCalled();
  fireEvent.click(container.querySelector("button.btn.danger")!);
  await screen.findByRole("status");
  expect(vi.mocked(api.debloaterRemoveUwp).mock.calls).toEqual([["clip"]]);
  expect(vi.mocked(api.debloaterRemoveProvisioned).mock.calls).toEqual([["Microsoft.Windows.DevHome"]]);
});

it("shows a failed status read without presenting stale controls", async () => {
  vi.mocked(api.debloaterTweaksList).mockResolvedValueOnce({ error: "Access denied", tweaks: [{ name: "stale" }] });
  render(<Debloater admin />);
  expect(await screen.findByText(/Access denied/)).toBeTruthy();
  expect(screen.queryByText("stale")).toBeNull();
});

it("keeps the page usable when one setting cannot be read", async () => {
  vi.mocked(api.debloaterTweaksList).mockResolvedValue({ tweaks: [
    { id: "a", name: "Alpha", desc: "", cat: "Privacy", applied: false, unreadable: true },
    { id: "b", name: "Beta", desc: "", cat: "Privacy", applied: false },
  ] });
  render(<Debloater admin />);
  expect((await screen.findByRole("switch", { name: "Alpha" }) as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByRole("switch", { name: "Beta" }) as HTMLButtonElement).disabled).toBe(false);
  expect(screen.getByRole("button", { name: /⚡/ }).textContent).toContain("(1)");
});
