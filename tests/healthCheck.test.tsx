import React from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { api } from "../src/api";
import HealthCheck from "../src/pages/HealthCheck";

vi.mock("../src/api", () => ({ api: { healthRun: vi.fn() } }));
beforeAll(() => { HTMLElement.prototype.scrollTo = vi.fn(); });
afterEach(cleanup);

async function runSfc(result: string, output: string) {
  vi.mocked(api.healthRun).mockResolvedValueOnce({ kind: "sfc", label: "SFC /scannow", result, output });
  render(<HealthCheck admin />);
  const card = screen.getByText("SFC /scannow", { selector: "span" }).closest(".card") as HTMLElement;
  fireEvent.click(within(card).getByRole("button"));
  const log = (await screen.findByText("Live Log")).closest(".card") as HTMLElement;
  return within(log);
}

it("keeps the Windows verdict visible after many progress lines", async () => {
  const progress = Array.from({ length: 100 }, (_, i) => `Überprüfung ${i + 1} % abgeschlossen.`);
  const verdict = "Der Windows-Ressourcenschutz hat keine Integritätsverletzungen gefunden.";
  const log = await runSfc("clean", [...progress, verdict, "SFC_EXIT:0"].join("\n"));
  expect(await log.findByText(verdict, { exact: false })).toBeTruthy();
});

it("explains an inconclusive SFC result when only progress and exit zero are available", async () => {
  const log = await runSfc("unknown", "Überprüfung 100 % abgeschlossen.\nSFC_EXIT:0");
  expect(await log.findByText(/kein eindeutiger Befund/i)).toBeTruthy();
});
