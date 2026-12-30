import React from "react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

const mocks = vi.hoisted(() => ({
  diskDrives: vi.fn(), diskLargest: vi.fn(), diskTempAge: vi.fn(), diskDelete: vi.fn(), diskDeleteDuplicates: vi.fn(), diskDuplicates: vi.fn(), diskMove: vi.fn(),
}));
vi.mock("../src/api", () => ({ api: mocks, fmtBytes: (n: number) => `${n} B` }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
vi.mock("../src/components/Organizer", () => ({ Organizer: ({ onChanged }: { onChanged?: () => void }) => <button onClick={onChanged}>organizerChange</button> }));
import DiskAnalyzer from "../src/pages/DiskAnalyzer";

const drive = (name: string) => ({
  name, root: `${name}:\\`, used: 10, free: 20, total: 30, pct: 33,
  usedFmt: "10 B", freeFmt: "20 B", totFmt: "30 B",
});
const file = (name: string) => ({
  name, deleteTarget: "identity-" + name, path: `C:\\Users\\Test\\Downloads\\${name}`, size: 10,
  sizeFmt: "10 B", ext: "bin", modified: 0,
});
const scan = () => ({
  files: [file("alpha.bin"), file("beta.bin")], folders: [],
  fileCount: 2, totalSize: 20, totalSizeFmt: "20 B", capped: false,
  skippedErrors: 2, excludedEntries: 1,
});

beforeEach(() => {
  vi.resetAllMocks();
  mocks.diskDrives.mockResolvedValue({ drives: [drive("C"), drive("D")] });
  mocks.diskLargest.mockResolvedValue(scan());
});
afterEach(cleanup);

it("keeps an in-flight duplicate scan and its results across tab switches without scanning unopened tabs", async () => {
  let finish!: (value: unknown) => void;
  mocks.diskDuplicates.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  expect(mocks.diskTempAge).not.toHaveBeenCalled();
  expect(mocks.diskDuplicates).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskTabLargest/ }));
  expect(within(screen.getByRole("region")).getByText("alpha.bin")).toBeTruthy();
  expect(mocks.diskLargest).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  expect(screen.getByRole("status").textContent).toContain("diskDuplicateScanning");
  expect(mocks.diskDuplicates).toHaveBeenCalledTimes(1);
  await act(async () => { finish({ groups: [], checked: 12, totalWasted: 0, totalWastedFmt: "0 B" }); });
  await screen.findByText(/diskNoDuplicates/);
  fireEvent.click(screen.getByRole("button", { name: /diskTabLargest/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  expect(within(screen.getByRole("region")).getByText(/diskNoDuplicates/)).toBeTruthy();
  expect(mocks.diskDuplicates).toHaveBeenCalledTimes(1);
  expect(mocks.diskTempAge).not.toHaveBeenCalled();
});

it("keeps per-drive results and Temp results until an explicit rescan", async () => {
  mocks.diskTempAge.mockResolvedValue({ buckets: [], totalCount: 0, totalSize: 0, totalSizeFmt: "0 B", dirs: [] });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByText("D:"));
  await waitFor(() => expect(mocks.diskLargest).toHaveBeenCalledTimes(2));
  await within(screen.getByRole("region")).findByText("alpha.bin");
  fireEvent.click(screen.getByText("C:"));
  expect(within(screen.getByRole("region")).getByText("alpha.bin")).toBeTruthy();
  expect(mocks.diskLargest).toHaveBeenCalledTimes(2);
  fireEvent.click(screen.getByRole("button", { name: /diskTabTemp/ }));
  await screen.findByText("diskTempScope");
  fireEvent.click(screen.getByRole("button", { name: /diskTabLargest/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskTabTemp/ }));
  expect(within(screen.getByRole("region")).getByText("diskTempScope")).toBeTruthy();
  expect(mocks.diskTempAge).toHaveBeenCalledTimes(1);
  fireEvent.click(within(screen.getByRole("region")).getByRole("button", { name: "refresh2" }));
  await waitFor(() => expect(mocks.diskTempAge).toHaveBeenCalledTimes(2));
});

it("invalidates cached scans after organizer file changes without starting hidden scans", async () => {
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabOrganize/ }));
  fireEvent.click(screen.getByRole("button", { name: "organizerChange" }));
  expect(mocks.diskLargest).toHaveBeenCalledTimes(1);
  fireEvent.click(screen.getByRole("button", { name: /diskTabLargest/ }));
  await waitFor(() => expect(mocks.diskLargest).toHaveBeenCalledTimes(2));
});

it("refreshes the visible cached tab when an operation finishes in a hidden tab", async () => {
  const groups = [{ hash: "abc", size: 10, sizeFmt: "10 B", count: 2, wasted: 10, wastedFmt: "10 B", files: [file("first.bin"), file("copy.bin")] }];
  mocks.diskDuplicates.mockResolvedValue({ groups, checked: 2, totalWasted: 10, totalWastedFmt: "10 B" });
  let finish!: (value: unknown) => void;
  mocks.diskDeleteDuplicates.mockReturnValue(new Promise(resolve => { finish = resolve; }));
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  await screen.findByText("first.bin");
  fireEvent.click(screen.getByRole("button", { name: "diskSelectCopies" }));
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  fireEvent.click(screen.getByRole("button", { name: "diskYesDelete" }));
  fireEvent.click(screen.getByRole("button", { name: /diskTabLargest/ }));
  expect(mocks.diskLargest).toHaveBeenCalledTimes(1);
  fireEvent.click(within(screen.getByRole("region")).getByText("alpha.bin"));
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "diskMove" })).toHaveProperty("disabled", true);
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  expect(mocks.diskDeleteDuplicates).toHaveBeenCalledTimes(1);
  expect(mocks.diskDelete).not.toHaveBeenCalled();
  await act(async () => { finish({ deleted: 1, failed: 0, errors: [] }); });
  await waitFor(() => expect(mocks.diskLargest).toHaveBeenCalledTimes(2));
  fireEvent.click(await within(screen.getByRole("region")).findByText("alpha.bin"));
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", false);
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  expect(within(screen.getByRole("region")).getByText(/1 diskDeleted/)).toBeTruthy();
});

it("releases the cross-tab mutation lock after a rejected operation", async () => {
  let fail!: (reason: Error) => void;
  mocks.diskDelete.mockReturnValue(new Promise((_, reject) => { fail = reject; }));
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByText("alpha.bin"));
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  fireEvent.click(screen.getByRole("button", { name: "diskYesDelete" }));
  fireEvent.click(screen.getByText("D:"));
  fireEvent.click(await within(screen.getByRole("region")).findByText("alpha.bin"));
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", true);
  await act(async () => { fail(new Error("delete refused")); });
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", false);
  fireEvent.click(screen.getByText("C:"));
  expect(within(screen.getByRole("region")).getByText(/delete refused/)).toBeTruthy();
});

it("shows duplicate scan scope, backend errors and a working retry", async () => {
  mocks.diskDuplicates.mockResolvedValueOnce({ error: "Excluded system folder" })
    .mockResolvedValueOnce({ groups: [], checked: 0, totalWasted: 0, totalWastedFmt: "0 B", excludedEntries: 4, skippedErrors: 2, capped: true });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  expect(screen.getByText("diskDuplicateScope")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  expect((await screen.findByRole("alert")).textContent).toContain("Excluded system folder");
  expect(screen.queryByText(/diskNoDuplicates/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  await screen.findByText("diskDuplicateExcluded");
  expect(screen.getByText("diskDuplicatePartial")).toBeTruthy();
  expect(screen.getByText("diskDuplicateCapped")).toBeTruthy();
  expect(mocks.diskDuplicates).toHaveBeenLastCalledWith("C:\\");
});

it("blocks deletion of an entire duplicate group even when selection changes during confirmation", async () => {
  const files = [file("first.bin"), file("copy.bin")];
  const otherFiles = [file("second.bin"), file("other-copy.bin")];
  const groups = [files, otherFiles].map((pair, i) => ({
    hash: String(i).repeat(64), size: 10, sizeFmt: "10 B", count: 2, wasted: 10, wastedFmt: "10 B", files: pair,
  }));
  const searches = vi.spyOn(groups, "find");
  mocks.diskDuplicates.mockResolvedValue({ groups, checked: 4, totalWasted: 20, totalWastedFmt: "20 B" });
  mocks.diskDeleteDuplicates.mockResolvedValue({ deleted: 2, failed: 0, errors: [] });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  fireEvent.click(await screen.findByText("first.bin"));
  fireEvent.click(screen.getByRole("button", { name: "diskSelectCopies" }));
  expect(screen.getByText(/diskSelected/).textContent).toContain("20 B");
  expect(searches).not.toHaveBeenCalled();
  const first = screen.getByTitle(files[0].path);
  fireEvent.click(first);
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", true);
  expect(screen.getByRole("button", { name: "diskMove" })).toHaveProperty("disabled", false);
  fireEvent.click(first);
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  fireEvent.click(first);
  expect(screen.queryByRole("button", { name: "diskYesDelete" })).toBeNull();
  expect(screen.getByRole("button", { name: "diskDelete" })).toHaveProperty("disabled", true);
  expect(mocks.diskDelete).not.toHaveBeenCalled();
  expect(mocks.diskDeleteDuplicates).not.toHaveBeenCalled();
  fireEvent.click(screen.getByTitle(files[1].path));
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  fireEvent.click(screen.getByRole("button", { name: "diskYesDelete" }));
  await waitFor(() => expect(mocks.diskDeleteDuplicates).toHaveBeenCalledTimes(1));
  expect(mocks.diskDeleteDuplicates).toHaveBeenCalledWith([
    { hash: groups[0].hash, size: 10, keep: [files[1].path], remove: [files[0].path] },
    { hash: groups[1].hash, size: 10, keep: [otherFiles[0].path], remove: [otherFiles[1].path] },
  ]);
  expect(mocks.diskDelete).not.toHaveBeenCalled();
});

it("clears old duplicate selections and results while rescanning", async () => {
  const groups = [{ hash: "abc", size: 10, sizeFmt: "10 B", count: 2, wasted: 10, wastedFmt: "10 B", files: [file("first.bin"), file("copy.bin")] }];
  mocks.diskDuplicates.mockResolvedValueOnce({ groups, checked: 2, totalWasted: 10, totalWastedFmt: "10 B" })
    .mockImplementationOnce(() => new Promise(() => {}));
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  await screen.findByText("first.bin");
  fireEvent.click(screen.getByRole("button", { name: "diskSelectCopies" }));
  expect(screen.getByRole("button", { name: "diskDelete" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /diskRescan/ }));
  expect(screen.getByRole("status").textContent).toContain("diskDuplicateScanning");
  expect(screen.queryByText("first.bin")).toBeNull();
  expect(screen.queryByRole("button", { name: "diskDelete" })).toBeNull();
});

it.each(["delete", "move"])("preserves duplicate %s failure feedback through automatic rescan", async operation => {
  const groups = [{ hash: "abc", size: 10, sizeFmt: "10 B", count: 2, wasted: 10, wastedFmt: "10 B", files: [file("first.bin"), file("copy.bin")] }];
  mocks.diskDuplicates.mockResolvedValue({ groups, checked: 2, totalWasted: 10, totalWastedFmt: "10 B" });
  mocks.diskDeleteDuplicates.mockResolvedValue({ deleted: 0, failed: 1, errors: ["access denied"] });
  mocks.diskMove.mockResolvedValue({ moved: 0, failed: 1, errors: ["access denied"] });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabDuplicates/ }));
  fireEvent.click(screen.getByRole("button", { name: /diskScanDupes/ }));
  await screen.findByText("first.bin");
  fireEvent.click(screen.getByRole("button", { name: "diskSelectCopies" }));
  if (operation === "delete") {
    fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
    fireEvent.click(screen.getByRole("button", { name: "diskYesDelete" }));
  } else {
    fireEvent.click(screen.getByRole("button", { name: "diskMove" }));
    fireEvent.change(screen.getByRole("combobox"), { target: { value: "D:\\" } });
    fireEvent.click(screen.getByRole("button", { name: "diskDoMove" }));
  }
  await waitFor(() => expect(mocks.diskDuplicates).toHaveBeenCalledTimes(2));
  expect(await screen.findByText(/access denied/)).toBeTruthy();
  expect(screen.getByText("first.bin")).toBeTruthy();
});

it("shows backend scan failures instead of treating them as empty results", async () => {
  mocks.diskLargest.mockResolvedValue({ error: "Root access denied" });
  render(<DiskAnalyzer />);
  expect(await screen.findByText("Error: Root access denied")).toBeTruthy();
  expect(screen.queryByText("diskNoScannedFiles")).toBeNull();
  expect(screen.queryByRole("table")).toBeNull();
});

it("discloses partial coverage and clears destructive selections when filtering", async () => {
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  expect(screen.getByText("diskPartialScan")).toBeTruthy();
  expect(screen.getByText("diskExcludedEntries")).toBeTruthy();
  fireEvent.click(screen.getByText("alpha.bin"));
  expect(screen.getByRole("button", { name: "diskDelete" })).toBeTruthy();
  fireEvent.change(screen.getByPlaceholderText("diskFilter"), { target: { value: "Downloads" } });
  expect(screen.getByText("alpha.bin")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "diskDelete" })).toBeNull();
  fireEvent.change(screen.getByPlaceholderText("diskFilter"), { target: { value: "absent" } });
  expect(screen.getByText("diskNoFilterMatches")).toBeTruthy();
});

it("shows initial Temp errors with retry and hides unrelated drive selection", async () => {
  mocks.diskTempAge.mockRejectedValueOnce(new Error("Temp unavailable"));
  mocks.diskTempAge.mockResolvedValue({
    buckets: [], totalCount: 0, totalSize: 0, totalSizeFmt: "0 B", dirs: [],
  });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabTemp/ }));
  expect((await screen.findByRole("alert")).textContent).toContain("Temp unavailable");
  expect(screen.queryByText("C:")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "diskRescan" }));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(mocks.diskTempAge).toHaveBeenCalledTimes(2);
});

it("refreshes usage after deletion and preserves the selected drive", async () => {
  mocks.diskLargest.mockImplementation((root: string) => Promise.resolve({
    ...scan(), files: scan().files.map(item => ({ ...item, path: item.path.replace("C:\\", root) })),
  }));
  mocks.diskDelete.mockResolvedValue({ deleted: 1, failed: 0, errors: [] });
  render(<DiskAnalyzer />);
  await screen.findByText("D:");
  fireEvent.click(screen.getByText("D:"));
  await waitFor(() => expect(mocks.diskLargest).toHaveBeenLastCalledWith("D:\\", 50));
  fireEvent.click(await within(screen.getByRole("region")).findByText("alpha.bin"));
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  expect(mocks.diskDelete).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "diskYesDelete" }));
  await waitFor(() => expect(mocks.diskDrives).toHaveBeenCalledTimes(2));
  expect(mocks.diskDelete).toHaveBeenCalledWith(["identity-alpha.bin"]);
  expect(screen.getByText("D:").closest('[role="button"]')?.getAttribute("aria-pressed")).toBe("true");
});

it("keeps partial Temp results visible with filesystem failure details", async () => {
  mocks.diskTempAge.mockResolvedValue({
    buckets: [], totalCount: 1, totalSize: 5, totalSizeFmt: "5 B",
    dirs: ["C:\\Temp"], errors: ["C:\\Windows\\Temp: access denied"],
  });
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByRole("button", { name: /diskTabTemp/ }));
  expect((await screen.findByRole("alert")).textContent).toContain("access denied");
  expect(screen.getByText("5 B")).toBeTruthy();
});

it("surfaces drive inventory errors and supports retry", async () => {
  mocks.diskDrives.mockResolvedValueOnce({ drives: [], error: "Drive provider failed" });
  render(<DiskAnalyzer />);
  expect(await screen.findByText("Error: Drive provider failed")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "diskRefreshDrives" }));
  await screen.findByText("D:");
  expect(screen.queryByText("Error: Drive provider failed")).toBeNull();
});

it.each([["diskDelete", "diskYesDelete"], ["diskMove", "diskDoMove"]])(
  "invalidates %s on edits and rescans even when the same path is reselected", async (start, accept) => {
    render(<DiskAnalyzer />);
    fireEvent.click(await screen.findByText("alpha.bin"));
    fireEvent.click(screen.getByRole("button", { name: start }));
    expect(screen.getByRole("listitem").textContent).toBe(file("alpha.bin").path);
    fireEvent.click(screen.getByText("beta.bin"));
    expect(screen.queryByRole("button", { name: accept })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: start }));
    fireEvent.click(screen.getByRole("button", { name: "diskRescan" }));
    fireEvent.click(await screen.findByText("alpha.bin"));
    expect(screen.queryByRole("button", { name: accept })).toBeNull();
    expect(mocks.diskDelete).not.toHaveBeenCalled();
    expect(mocks.diskMove).not.toHaveBeenCalled();
  },
);

it("drops a pending confirmation even when a refreshed drive has the same letter", async () => {
  render(<DiskAnalyzer />);
  fireEvent.click(await screen.findByText("alpha.bin"));
  fireEvent.click(screen.getByRole("button", { name: "diskDelete" }));
  expect(screen.getByText("diskYesDelete")).toBeTruthy();
  fireEvent.click(screen.getByText("diskRefreshDrives"));
  await screen.findByText("alpha.bin");
  expect(mocks.diskLargest).toHaveBeenCalledTimes(2);
  expect(screen.queryByText("diskYesDelete")).toBeNull();
  expect(screen.queryByText("diskDelete")).toBeNull();
});

it("warns about recursive deletion and counts nested selections only once", async () => {
  mocks.diskLargest.mockResolvedValue({ ...scan(), folders: ["A", "A\\B", "AB"].map(relPath =>
    ({ ...file(relPath), relPath, pct: 10 })) });
  mocks.diskDelete.mockResolvedValue({deleted: 2, failed: 0});
  render(<DiskAnalyzer />);
  await screen.findByText("alpha.bin");
  fireEvent.click(screen.getByText("diskFolders"));
  expect(screen.getByText("diskSelectAll")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("checkbox")[0]);
  fireEvent.click(screen.getByText("diskDelete"));
  expect(screen.getByText(/diskConfirmDelete/).textContent).toContain("(20 B)");
  expect(screen.getByText(/diskConfirmDelete/).textContent).toContain("diskRecursive");
  fireEvent.click(screen.getByText("diskYesDelete"));
  await waitFor(() => expect(mocks.diskDelete).toHaveBeenCalledWith(["identity-A", "identity-AB"]));
});
