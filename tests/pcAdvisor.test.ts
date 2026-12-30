import { describe, expect, it } from "vitest";
import { analyzeBottleneck, compositeOf, percentFaster, upgradePriority, HwProfileLike } from "../src/lib/pcAdvisor";

const unknown: HwProfileLike = {
  cpu: { name: "Unknown CPU", cores: 0, threads: 0, tier: "unknown" },
  gpu: { name: "Unknown", vramMb: 0, tier: "unknown" },
  ram: { totalMb: 0, speedMhz: 0, tier: "unknown" },
  storage: { tier: "unknown" },
};

describe("incomplete hardware inventory", () => {
  it("does not invent a score, bottleneck, improvement or upgrade priority", () => {
    const result = analyzeBottleneck(unknown);
    expect(result.components.every(c => c.score === null && c.rating === "unknown")).toBe(true);
    expect(result.compositeScore).toBeNull();
    expect(result.weakest).toBeNull();
    expect(result.cpuGpuImbalance).toBe("unknown");
    expect(upgradePriority(result)).toEqual([]);
    expect(percentFaster(result.compositeScore, 80)).toBeNull();
    expect(compositeOf(50, null, 70, 80)).toBeNull();
  });
  it("retains known components without rating a missing one", () => {
    const result = analyzeBottleneck({ ...unknown, ram: { totalMb: 4096, speedMhz: 2400 } });
    expect(upgradePriority(result)).toEqual([]);
    expect(result.components.find(c => c.key === "ram")?.rating).toBe("bottleneck");
    expect(result.compositeScore).toBeNull();
  });
});

it("withholds the purchase ranking if either processor score is missing", () => {
  const hardware = {
    ...unknown, cpu: { ...unknown.cpu, tier: "mid" }, gpu: { ...unknown.gpu, tier: "budget" },
    ram: { totalMb: 32768, speedMhz: 5600 }, storage: { tier: "nvme" },
  };
  expect(upgradePriority(analyzeBottleneck(hardware))[0].key).toBe("gpu");
  for (const key of ["cpu", "gpu"] as const) {
    expect(upgradePriority(analyzeBottleneck({ ...hardware, [key]: unknown[key] }))).toEqual([]);
  }
});
