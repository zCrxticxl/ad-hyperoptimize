import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import RegClean from "../src/pages/RegClean";
import AppUninstaller from "../src/pages/AppUninstaller";

const { restore, scan } = vi.hoisted(() => ({ restore: vi.fn(), scan: vi.fn() }));
vi.mock("../src/api", () => ({ api: {
  regcleanScan: scan,
  regcleanRestore: restore,
  regcleanListBackups: async () => [{ path: "legacy" }, { path: "new", wholeKey: false }],
  uninstallerList: async () => ({ apps: [{ name: "Example", installDate: 20260101, hive: "HKLM" }] }),
} }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ lang: "en", t: (key: string) => key }) }));
afterEach(() => { cleanup(); vi.clearAllMocks(); });

it("renders numeric installation dates", async () => {
  render(<AppUninstaller admin />);
  expect(await screen.findByText(/01.01.2026/)).toBeTruthy();
});

it.each([[0, "regRestoreFailed"], [1, "regRestorePartial"]] as const)(
  "confirms whole-key imports and blocks other restores through refresh (%i restored)",
  async (restored, message) => {
    const data = { total: 0, counts: {}, orphans: [] };
    let finish!: () => void;
    scan.mockResolvedValueOnce(data).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(data);
    }));
    restore.mockResolvedValue({ restored, errors: ["conflict in Run"] });
    render(<RegClean admin />);
    fireEvent.click(await screen.findByText(/regRestoreBtn/));
    fireEvent.click((await screen.findAllByText("regRestore"))[0]);
    expect(screen.getByText("regRestoreWhole")).toBeTruthy();
    expect(restore).not.toHaveBeenCalled();
    fireEvent.click(screen.getByText("regRestoreProceed"));
    expect(await screen.findByText(/conflict in Run/)).toHaveProperty("textContent", expect.stringContaining(message));
    expect(screen.getByText("regRestore")).toHaveProperty("disabled", true);
    finish();
    await waitFor(() => expect(screen.getAllByText("regRestore")).toHaveLength(2));
    fireEvent.click(screen.getAllByText("regRestore")[1]);
    expect(screen.getByText("regRestoreConfirm")).toBeTruthy();
    expect(restore).toHaveBeenCalledTimes(1);
  }
);
