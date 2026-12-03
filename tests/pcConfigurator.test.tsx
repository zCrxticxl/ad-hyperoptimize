import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { PSUS } from "../src/data/hardwareCatalog";

vi.mock("../src/hooks/useHwProfile", () => ({
  useHwProfileState: () => ({ profile: null, loading: false, error: null, updatedAt: null, refresh: vi.fn() }),
  useHwProfile: () => ({
    cpu: { name: "Unknown CPU", cores: 0, threads: 0, tier: "unknown" },
    gpu: { name: "Unknown", vramMb: 0, tier: "unknown", isIntegrated: false },
    ram: { totalMb: 0, speedMhz: 0, tier: "unknown" },
    storage: { tier: "unknown" },
  }),
}));
vi.mock("../src/api", () => ({ api: { fullScan: vi.fn().mockResolvedValue({}), openPath: vi.fn() } }));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "de" }) }));
import PcConfigurator from "../src/pages/PcConfigurator";

afterEach(cleanup);

it("keeps manual configuration available without inventing hardware comparisons", async () => {
  const { container } = render(<PcConfigurator />);
  await waitFor(() => expect(screen.getAllByText("diagUnknown").length).toBeGreaterThan(0));
  expect(screen.queryByText("pcconfImbalanceBalanced")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "pcconfTabConfigurator" }));
  expect(screen.getByText("pcconfSelectCpu")).toBeTruthy();
  const psuSelect = Array.from(container.querySelectorAll("select")).find(select =>
    Array.from(select.options).some(option => option.value === PSUS[0].id));
  expect(psuSelect).toBeTruthy();
  fireEvent.change(psuSelect!, { target: { value: PSUS[0].id } });
  expect(screen.queryByText("pcconfPsuOk")).toBeNull();
  expect(screen.queryByText("pcconfPsuInsufficient")).toBeNull();
  expect(screen.queryByText("pcconfSameAsCurrent")).toBeNull();
  expect(container.textContent).not.toContain("NaN");
});
