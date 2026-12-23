import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { api } from "../src/api";
import { benchRows, CardLabels, fpsRows, hardwareSpecs } from "../src/lib/pcCard";
import { changesDe } from "../src/locales/changes";
import PcCard from "../src/pages/PcCard";

vi.mock("../src/api", () => ({ api: {
  hwProfile: vi.fn(), benchHistory: vi.fn(), fpsRuns: vi.fn(), fpsCompare: vi.fn(), cardSave: vi.fn(), openPath: vi.fn(),
} }));

const labels: CardLabels = { cores: "{c}C/{t}T", storage: "Storage", single: "single", multi: "multi", memory: "mem", disk: "disk", avg: "avg", low: "low", noise: "noise" };
const hw = {
  cpu: { name: "AMD Ryzen 7 7800X3D 8-Core Processor", cores: 8, threads: 16 },
  gpu: { name: "NVIDIA GeForce RTX 4080", vramMb: 16376, driver: "32.0" },
  ram: { totalMb: 32768, speedMhz: 6000, sticks: 2, ramType: "DDR5" },
  storage: { hasNvme: true, hasSsd: true, hasHdd: true },
  hostname: "SECRET-PC", serial: "SECRET-SN",
};
const metric = (name: string, verdict: string, before: number, after: number) =>
  ({ metric: name, verdict, detail: { before, after, diffPct: (after / before - 1) * 100 } });

/** Records what is drawn; jsdom has no canvas. */
let drawn: string[] = [];
const context = () => new Proxy({ measureText: (s: string) => ({ width: s.length * 8 }), fillText: (s: string) => drawn.push(s) } as any, {
  get: (o, k) => k in o ? o[k] : k === "createLinearGradient" || k === "createRadialGradient" ? () => ({ addColorStop() {} }) : () => {},
});

beforeEach(() => {
  drawn = [];
  vi.clearAllMocks();
  HTMLCanvasElement.prototype.getContext = vi.fn(context) as any;
  HTMLCanvasElement.prototype.toBlob = function (cb: BlobCallback) { cb({ arrayBuffer: async () => new Uint8Array([137, 80]).buffer } as Blob); };
  vi.mocked(api.hwProfile).mockResolvedValue(hw);
  vi.mocked(api.openPath).mockResolvedValue(undefined);
  vi.mocked(api.benchHistory).mockResolvedValue([]);
  vi.mocked(api.fpsRuns).mockResolvedValue({ runs: [] });
});
afterEach(cleanup);

it("puts only the chosen hardware fields on the card", () => {
  const specs = hardwareSpecs(hw, labels);
  expect(specs.map(s => s.value)).toEqual(["AMD Ryzen 7 7800X3D", "NVIDIA GeForce RTX 4080", "32 GB DDR5", "NVMe SSD + HDD"]);
  expect(specs[0].sub).toBe("8C/16T");
  expect(specs[1].sub).toBe("16 GB VRAM");
  expect(JSON.stringify(specs)).not.toContain("SECRET");
  expect(hardwareSpecs({ cpu: { name: "Unknown CPU", cores: 0 }, gpu: { name: "Unknown" } }, labels)).toEqual([]);
  expect(hardwareSpecs({ cpu: { name: "Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz", cores: 8, threads: 8 } }, labels)[0].value).toBe("Intel Core i7-9700K");
});

it("uses the latest benchmark and skips a failed disk read", () => {
  const rows = benchRows([{ kind: "memory", copyGBs: 10 }, { kind: "memory", copyGBs: 20.5 }, { kind: "disk", seqReadMBs: -1 }], labels, "en");
  expect(rows).toEqual([{ label: "mem", value: "20.5 GB/s" }]);
});

it("never presents noise or too few runs as a gain", () => {
  expect(fpsRows("CS2", [metric("avgFps", "tooFewRuns", 100, 150)], labels, "en")).toBeNull();
  const fps = fpsRows("CS2", [metric("avgFps", "better", 100, 110), metric("low1Fps", "withinNoise", 60, 61)], labels, "en")!;
  expect(fps.rows.map(r => [r.change, r.tone])).toEqual([["+10 %", "better"], ["noise", "noise"]]);
});

it("draws the card, reacts to the options and saves it", async () => {
  vi.mocked(api.benchHistory).mockResolvedValue([{ kind: "memory", copyGBs: 20 }]);
  vi.mocked(api.cardSave).mockResolvedValue("C:\\cards\\a.png");
  render(<PcCard go={vi.fn()} />);
  await screen.findByRole("img", { name: changesDe.pcAlt });
  expect(drawn).toContain("BENCHMARK");
  expect(drawn.join()).not.toContain("SECRET");

  drawn = [];
  fireEvent.click(screen.getByRole("checkbox", { name: changesDe.pcShowBench }));
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "Battle station" } });
  expect(drawn).toContain("Battle station");
  expect(drawn.slice(drawn.indexOf("Battle station"))).not.toContain("BENCHMARK");
  expect(screen.getByRole("checkbox", { name: changesDe.pcShowFps })).toHaveProperty("disabled", true);

  fireEvent.click(screen.getByRole("button", { name: changesDe.pcSave }));
  fireEvent.click(await screen.findByRole("button", { name: changesDe.pcShow }));
  expect(api.cardSave).toHaveBeenCalledWith([137, 80]);
  expect(api.openPath).toHaveBeenCalledWith("C:\\cards\\a.png");
});

it("reports a clipboard failure and unreadable hardware", async () => {
  vi.stubGlobal("ClipboardItem", class {});
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { write: vi.fn().mockRejectedValue(new Error("blocked")) } });
  const page = render(<PcCard go={vi.fn()} />);
  fireEvent.click(await screen.findByRole("button", { name: changesDe.pcCopy }));
  await waitFor(() => expect(screen.getByRole("status").textContent).toContain("blocked"));
  page.unmount();
  vi.unstubAllGlobals();
  vi.mocked(api.hwProfile).mockRejectedValue("no");
  render(<PcCard go={vi.fn()} />);
  expect((await screen.findByRole("alert")).textContent).toBe(changesDe.pcFailed);
});
