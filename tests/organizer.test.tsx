import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";

const mocks = vi.hoisted(() => ({
  organizerRuns: async () => ({ runs: [] }),
  organizerFolders: async () => ({ folders: [] }),
  organizerPreview: vi.fn(),
  organizerApply: vi.fn(),
}));
vi.mock("../src/api", () => ({ api: mocks, fmtBytes: String }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key }) }));
import { Organizer } from "../src/components/Organizer";

afterEach(() => { cleanup(); vi.restoreAllMocks(); });

it("clears edited previews and ignores late responses before confirming the source", async () => {
  const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
  const preview = (folder: string) => ({
    folder, byMonth: false, categories: [], skipped: [], uncategorized: [],
    items: [{ src: folder + "\\file", cat: "Code", size: 2 }],
  });
  let finish!: (value: unknown) => void;
  mocks.organizerPreview.mockResolvedValueOnce(preview("A"))
    .mockReturnValueOnce(new Promise(resolve => { finish = resolve; }))
    .mockResolvedValueOnce(preview("C"));
  render(<Organizer />);
  const input = screen.getByLabelText("diskOrganizeFolder");
  const edit = (value: string) => fireEvent.change(input, { target: { value } });
  const enter = () => fireEvent.keyDown(input, { key: "Enter" });
  edit("A"); enter();
  await screen.findByText(/diskMoveBtn/);
  edit("B");
  expect(screen.queryByText(/diskMoveBtn/)).toBeNull();
  enter();
  edit("C"); enter();
  await screen.findByText(/diskMoveBtn/);
  await act(async () => finish(preview("B")));
  fireEvent.click(screen.getByText(/diskMoveBtn/));
  expect(confirm).toHaveBeenCalledWith("C\n\norgConfirm");
  expect(mocks.organizerApply).not.toHaveBeenCalled();
});
