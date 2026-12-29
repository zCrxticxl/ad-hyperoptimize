import React from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import SystemCheck from "../src/pages/SystemCheck";

vi.mock("../src/hooks/useHealthScan", () => ({
  useHealthScan: () => ({ scan: {
    time: new Date().toISOString(), admin: false,
    system: { windows: {}, cpu: {}, gpus: [], ramMb: 8192, storage: {}, power: {} },
    items: [{ id: "sample", name: "Example", diagnosis: "unsupported", status: "unsupported" }],
    checks: [], gaming: [],
    summary: { notApplicable: 1, configured: 0, recommended: 0, failed: 0, attention: 0, review: 0, retiredActive: 0 },
  } }),
}));
afterEach(cleanup);

it("opens collapsed scan details and focuses the matching group in beginner mode", () => {
  const { container } = render(<SystemCheck mode="beginner" go={vi.fn()} />);
  const details = container.querySelector("details")!;
  expect(details.open).toBe(false);
  const target = screen.getByText("Example").closest("tbody")!;
  target.scrollIntoView = vi.fn();
  const link = container.querySelector(`button[aria-controls="${target.id}"]`)!;
  fireEvent.click(link);
  expect(details.open).toBe(true);
  expect(document.activeElement).toBe(target);
  expect(target.scrollIntoView).toHaveBeenCalledOnce();
});
