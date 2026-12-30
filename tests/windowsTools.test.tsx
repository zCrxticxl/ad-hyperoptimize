import React from "react";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import WindowsTools, { eventsCsv } from "../src/pages/WindowsTools";
import Security from "../src/pages/Security";

vi.mock("../src/api", () => ({
  fmtAge: () => "",
  api: {
    folderWatch: vi.fn(),
    folderUnwatch: vi.fn(),
    folderEvents: vi.fn(),
    dnsInventory: vi.fn(),
    dnsConfigure: vi.fn(),
    securityScan: vi.fn(),
    hostsListAll: vi.fn(),
    hostsSaveDocument: vi.fn(),
  },
}));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
  vi.restoreAllMocks();
});

it("releases a subscription if a pending start completes after navigation", async () => {
  let accept!: (id: string) => void;
  vi.mocked(api.folderWatch).mockReturnValue(
    new Promise((resolve) => {
      accept = resolve;
    }),
  );
  vi.mocked(api.folderUnwatch).mockResolvedValue(null);
  const view = render(<WindowsTools admin go={() => {}} />);
  fireEvent.change(screen.getByLabelText(/^(Ordner|Folder)$/), { target: { value: "C:\\test" } });
  fireEvent.click(screen.getByRole("button", { name: /Überwachung starten|Start watching/ }));
  view.unmount();
  accept("token");
  await waitFor(() => expect(api.folderUnwatch).toHaveBeenCalledWith("token"));
});

it("keeps the stop snapshot when an older poll completes and filters both sides of a rename", async () => {
  type Snapshot = Awaited<ReturnType<typeof api.folderEvents>>;
  let finishPoll!: (snapshot: Snapshot) => void;
  vi.mocked(api.folderWatch).mockResolvedValue("token");
  vi.mocked(api.folderEvents).mockReturnValue(new Promise((resolve) => { finishPoll = resolve; }));
  vi.mocked(api.folderUnwatch).mockResolvedValue({
    rows: [
      { kind: "rename-from", time: "12:00", paths: ["old.txt"] },
      { kind: "rename-to", time: "12:00", paths: ["new.txt"] },
      { kind: "create", time: "12:01", paths: ["other.txt"] },
    ],
    dropped: 0,
  });
  render(<WindowsTools admin go={() => {}} />);
  fireEvent.change(screen.getByLabelText(/^(Ordner|Folder)$/), { target: { value: "C:\\test" } });
  fireEvent.click(screen.getByRole("button", { name: /Überwachung starten|Start watching/ }));
  await waitFor(() => expect(api.folderEvents).toHaveBeenCalledWith("token"));
  fireEvent.click(screen.getByRole("button", { name: /Aufzeichnung stoppen|Stop recording/ }));
  await screen.findByText("old.txt", { exact: false });
  await act(async () => finishPoll({ rows: [], dropped: 0 }));
  fireEvent.change(screen.getByLabelText(/^(Ereignis|Event)$/), { target: { value: "rename" } });
  expect(screen.getByText("old.txt", { exact: false })).toBeTruthy();
  expect(screen.getByText("new.txt", { exact: false })).toBeTruthy();
  expect(screen.queryByText("other.txt", { exact: false })).toBeNull();
});

it("passes the selected family and distinguishes automatic DNS from effective servers", async () => {
  const row = {
    name: "Test Ethernet",
    id: "guid",
    family: "IPv6",
    servers: ["2001:db8::1"],
    configured: [],
    restore: ["2001:db8::2"],
  };
  vi.mocked(api.dnsInventory).mockResolvedValue({ adapters: [row] });
  vi.mocked(api.dnsConfigure).mockResolvedValue();
  const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
  render(<WindowsTools admin go={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Netzwerk|Network/ }));
  await screen.findByText(/2001:db8::1/);
  const undo = screen.getByRole("button", { name: /Letzte Änderung zurücknehmen|Undo last change/ });
  fireEvent.click(undo);
  await waitFor(() => expect(undo.hasAttribute("disabled")).toBe(false));
  expect(api.dnsConfigure).not.toHaveBeenCalled();
  fireEvent.click(undo);
  await waitFor(() => expect(api.dnsConfigure).toHaveBeenCalledWith(row, row.restore, true));
  expect(confirm).toHaveBeenLastCalledWith(expect.stringContaining("2001:db8::2"));
});

it("exports filenames as quoted CSV data", () => {
  const csv = eventsCsv([{ time: "10:00", kind: "rename", paths: ['=note,"copy"'] }]);
  expect(csv).toContain(`"'=note,""copy"""`);
});

it("keeps a conflicted hosts draft and submits its original revision, BOM and Windows line endings", async () => {
  vi.mocked(api.securityScan).mockResolvedValue({ data: { hosts: { active: [], disabled: [] } } });
  vi.mocked(api.hostsListAll).mockResolvedValue({
    active: [], disabled: [], document: "\uFEFF# comment\r\n", revision: "opened-revision",
  });
  vi.mocked(api.hostsSaveDocument).mockRejectedValue(new Error("hosts conflict"));
  vi.spyOn(window, "confirm").mockReturnValue(true);
  const view = render(<Security mode="expert" admin go={() => {}} />);
  fireEvent.click(await screen.findByRole("button", { name: /Einträge verwalten|Manage entries/ }));
  fireEvent.click(await screen.findByRole("button", { name: /Texteditor öffnen|Open text editor/ }));
  const editor = screen.getByRole("textbox", { name: /Vollständige Hosts-Datei|Full hosts file/ }) as HTMLTextAreaElement;
  const text = "# comment\n::1 alias1 alias2 # test\n";
  fireEvent.change(editor, { target: { value: text } });
  view.unmount();
  render(<Security mode="expert" admin go={() => {}} />);
  const restored = await screen.findByRole("textbox", { name: /Vollständige Hosts-Datei|Full hosts file/ });
  expect(restored).toHaveProperty("value", text);
  fireEvent.click(screen.getByRole("button", { name: /^(Speichern|Save)$/ }));
  await screen.findByText(/hosts conflict/);
  expect(restored).toHaveProperty("value", text);
  expect(api.hostsSaveDocument).toHaveBeenCalledWith("opened-revision", "\uFEFF# comment\r\n::1 alias1 alias2 # test\r\n");
});

it("keeps the DNS tab mounted until a failed change has been reported", async () => {
  const row = { name: "LAN", id: "a", family: "IPv4", servers: [], configured: [], restore: ["1.1.1.1"] };
  vi.mocked(api.dnsInventory).mockResolvedValue({ adapters: [row] });
  let fail!: (e: Error) => void;
  vi.mocked(api.dnsConfigure).mockReturnValue(new Promise((_, reject) => { fail = reject; }));
  vi.spyOn(window, "confirm").mockReturnValue(true);
  render(<WindowsTools admin go={() => {}} />);
  fireEvent.click(screen.getByRole("button", { name: /Netzwerk|Network/ }));
  const files = screen.getByRole("button", { name: /Dateien|Files/ });
  await waitFor(() => expect(files).toHaveProperty("disabled", false));
  fireEvent.click(screen.getByRole("button", { name: /Letzte Änderung zurücknehmen|Undo last change/ }));
  expect(files).toHaveProperty("disabled", true);
  fireEvent.click(files);
  await act(async () => fail(new Error("DNS refused")));
  expect(await screen.findByText(/DNS refused/)).toBeTruthy();
  expect(files).toHaveProperty("disabled", false);
});
