import React from "react";
import { act, cleanup, fireEvent, render, renderHook, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { matchGpu } from "../src/lib/pcAdvisor";
import { gpuLoad } from "../src/lib/gpuLoad";
import { FpsMeasure } from "../src/components/FpsMeasure";
import { StutterCard } from "../src/components/diag/StutterCard";
import { RamAssistant } from "../src/components/deep/RamAssistant";
import { HardwareCard } from "../src/components/deep/HardwareCard";
import PcCard from "../src/pages/PcCard";
import PcConfigurator from "../src/pages/PcConfigurator";
import { LangProvider, useLang } from "../src/i18n";

const api = vi.hoisted(() => ({
  fpsRuns: vi.fn(), fpsCompare: vi.fn(), sessionList: vi.fn(), sessionStatus: vi.fn(),
  sessionAnalyze: vi.fn(), sessionStop: vi.fn(), hwProfile: vi.fn(), benchHistory: vi.fn(),
  hwCheck: vi.fn(), gpuLinkLive: vi.fn(), fullScan: vi.fn(),
}));
vi.mock("../src/api", () => ({ api }));
vi.mock("../src/hooks/useHwProfile", () => ({
  useHwProfileState: () => ({ profile: null, loading: false, error: null, updatedAt: null, refresh: vi.fn() }),
  useHwProfile: () => ({
    cpu: { name: "Ryzen 5 5600", cores: 6, threads: 12, tier: "mid" },
    gpu: { name: "NVIDIA GeForce RTX 5060 Ti", vramMb: 16384, tier: "high" },
    ram: { totalMb: 16384, speedMhz: 3200, ramType: "DDR4" },
    storage: { tier: "sata_ssd" },
  }),
}));

afterEach(() => {
  cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); vi.resetAllMocks();
  localStorage.removeItem("lang");
});

it.each([
  ["AMD Radeon RX 580 Series", "rx580"], ["RX 5700 XT", "rx5700xt"], ["RX 5500", undefined],
  ["NVIDIA GeForce RTX 5060", "rtx5060"], ["NVIDIA GeForce RTX 5060 Ti", "rtx5060ti16"],
  ["RTX 4070", "rtx4070"], ["RTX 4070 Ti", "rtx4070ti"], ["RTX 4070 Super", "rtx4070super"],
  ["RTX 4070 Ti SUPER", "rtx4070tisuper"], ["RTX 40700", undefined],
])("matches whole GPU models including %s", (model, expected) => {
  expect(matchGpu(model!)?.id).toBe(expected);
});

it("checks VRAM for capacity-specific models", () => {
  expect(matchGpu("RTX 5060 Ti", 16384)?.id).toBe("rtx5060ti16");
  expect(matchGpu("RTX 5060 Ti", 8192)).toBeNull();
});

function config() {
  api.fullScan.mockResolvedValue({});
  const { t } = renderHook(useLang).result.current;
  render(<PcConfigurator />);
  fireEvent.click(screen.getByRole("button", { name: t("pcconfTabConfigurator") }));
  return t;
}

function choose(id: string) {
  const select = Array.from(document.querySelectorAll("select")).find(s =>
    Array.from(s.options).some(o => o.value === id))!;
  fireEvent.change(select, { target: { value: id } });
}

it("rates matching RAM and SATA storage equally", () => {
  const t = config();
  choose("ddr4-16-3200"); choose("sata-ssd-1tb");
  expect(screen.getByText(t("pcconfSameAsCurrent"))).toBeTruthy();
});

it("retains compatible RAM when choosing a CPU on the current socket", () => {
  config();
  choose("ddr4-16-3200"); choose("r7-5800x");
  expect(document.querySelectorAll("select")[2].value).toBe("ddr4-16-3200");
});

it("clears incompatible CPU and RAM including their prices on board change", () => {
  const t = config();
  fireEvent.click(screen.getByText(t("pcconfModeBuild")));
  choose("mobo-b550");
  const cpu = document.querySelectorAll("select")[1].options[1].value;
  choose(cpu); choose("ddr4-16-3200");
  choose("mobo-b650");
  expect(screen.getByText(t("pcconfTotalUsed")).nextElementSibling?.textContent).toBe("$110");
  choose("mobo-b550");
  expect(document.querySelectorAll("select")[1].value).toBe("");
  expect(document.querySelectorAll("select")[3].value).toBe("");
});

it("discards late comparisons after a game switch", async () => {
  const { t } = renderHook(useLang).result.current;
  api.fpsRuns.mockResolvedValue({ runs: ["A","B"].map(game => ({
    game, id: game, otherApps: [], stats: { avgFps: 60, low1Fps: 40, low01Fps: 30, seconds: 10 },
  })) });
  const result = (metric: string) => ({ metrics: [{ metric, verdict: "tooFewRuns", detail: {} }] });
  let resolve!: (v: unknown) => void;
  api.fpsCompare.mockReturnValueOnce(new Promise(r => { resolve = r; })).mockResolvedValue(result("low1Fps"));
  render(<FpsMeasure />);
  fireEvent.click(await screen.findByRole("button", { name: "B" }));
  await act(async () => resolve(result("avgFps")));
  expect(screen.getAllByText(t("fpsMetric_low1Fps"))).toHaveLength(2);
  expect(screen.getAllByText(t("fpsMetric_avgFps"))).toHaveLength(1);
});

it("locks deletion and other analyses until stop analysis finishes", async () => {
  const { t } = renderHook(useLang).result.current;
  api.sessionList.mockResolvedValue({ sessions: [{ id: "s", seconds: 5 }] });
  api.sessionStatus.mockResolvedValue({ running: true });
  api.sessionStop.mockResolvedValue({ saved: true, id: "s" });
  let finish!: (v: unknown) => void;
  api.sessionAnalyze.mockReturnValue(new Promise(r => { finish = r; }));
  render(<StutterCard />);
  fireEvent.click(await screen.findByRole("button", { name: "■ " + t("stuStop") }));
  await waitFor(() => expect(api.sessionAnalyze).toHaveBeenCalledWith("s"));
  expect(screen.getByText("🗑").hasAttribute("disabled")).toBe(true);
  expect(screen.getByText(t("stuAnalyze")).hasAttribute("disabled")).toBe(true);
  await act(async () => finish({ id: "s", game: "TestGame" }));
  expect(screen.getByText("TestGame")).toBeTruthy();
});

it("keeps the PC card usable when FPS history cannot be read", async () => {
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  api.hwProfile.mockResolvedValue({ ram: { totalMb: 16384 } });
  api.benchHistory.mockResolvedValue([]);
  api.fpsRuns.mockResolvedValue({ runs: [], error: "broken history" });
  render(<PcCard go={vi.fn()} />);
  expect((await screen.findByRole("alert")).textContent).toBe("broken history");
  expect(document.querySelector("canvas")).toBeTruthy();
});

it("shows unknown memory speed without BIOS steps", () => {
  const { t } = renderHook(useLang).result.current;
  render(<RamAssistant plan={{ configured: null, rated: 3200, target: null, platform: "am4",
    ddr: "DDR4", xmpOff: null, fclk: null, steps: [] }} onRecheck={vi.fn()} />);
  expect(document.body.textContent).toContain(t("ramUnknown"));
  expect(screen.queryByText(t("ramOpen"))).toBeNull();
});

it("reports unavailable WebGL", async () => {
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  await expect(gpuLoad(1)).resolves.toBe(false);
});

it.each([[false, 80], [true, 0], [true, 75]] as const)("checks WebGL %s and utilization %s", async (ok, util) => {
  const { t } = renderHook(useLang).result.current;
  vi.spyOn(await import("../src/lib/gpuLoad"), "gpuLoad").mockResolvedValue(ok);
  api.hwCheck.mockResolvedValue({ ram: { mode: "unknown", modules: [], channels: [], hints: [] },
    links: { gpus: [], nvme: [] }, power: { settings: [] }, usb: { controllers: [] } });
  api.gpuLinkLive.mockResolvedValue({ util, verdict: "gen", curGen: 1, maxGen: 4, curWidth: 16, maxWidth: 16 });
  render(<HardwareCard admin={false} />);
  const button = await screen.findByText(t("hwTestLoad"));
  vi.useFakeTimers();
  fireEvent.click(button);
  await act(async () => { await vi.advanceTimersByTimeAsync(5100); });
  expect(document.body.textContent?.includes(t("hwUnderLoad") + ": Gen")).toBe(ok && util > 0);
  expect(document.body.textContent?.includes(t("hwLinkGen"))).toBe(ok && util > 0);
});

it.each(["de", "en"])("describes both storage locations and neutral HVCI advice in %s", lang => {
  localStorage.setItem("lang", lang);
  function Probe() {
    const { t } = useLang();
    return <>{t("settingsDataNote")} {t("findHvciActiveDetail")} {t("findHvciActiveRec")}</>;
  }
  render(<LangProvider><Probe /></LangProvider>);
  expect(document.body.textContent).toContain("%APPDATA%\\PCOptSuite");
  expect(document.body.textContent).toContain("%ProgramData%\\ADHyperOptimize");
  expect(document.body.textContent).toContain("HVCI");
  expect(document.body.textContent).not.toMatch(/maxim|toggle|umschalten|never|ändert keine/i);
});
