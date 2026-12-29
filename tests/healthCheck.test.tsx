import React from "react";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, expect, it, vi } from "vitest";
import { api } from "../src/api";
import { LangProvider } from "../src/i18n";
import HealthCheck from "../src/pages/HealthCheck";

vi.mock("../src/api", () => ({ api: { healthRun: vi.fn() } }));
beforeAll(() => { HTMLElement.prototype.scrollTo = vi.fn(); });
afterEach(cleanup);

it.each([
  ["de", /auch wenn SFC keine Fehler meldet/, /Windows neu/, /nach der Reparatur/, /Optional/],
  ["en", /even if SFC says Clean/, /Restart Windows if prompted/, /After the repair/, /Optional/],
  ["fr", /même si SFC ne signale aucune erreur/, /si le système vous le demande/, /Après la réparation/, /Facultatif/],
] as const)("explains the repair order even with a clean SFC result (%s)", (lang, clean, restart, verify, optional) => {
  const saved = localStorage.getItem("lang");
  try {
    localStorage.setItem("lang", lang);
    render(<LangProvider><HealthCheck admin /></LangProvider>);
    const steps = within(screen.getByRole("list")).getAllByRole("listitem");
    expect(steps.map(step => step.querySelector("strong")?.textContent)).toEqual([
      "DISM CheckHealth", "DISM RestoreHealth", "SFC /scannow", "DISM ScanHealth", "DISM ComponentCleanup",
    ]);
    expect(steps[1].textContent).toMatch(clean);
    expect(steps[1].textContent).toMatch(restart);
    expect(steps[3].textContent).toMatch(verify);
    expect(steps[4].textContent).toMatch(optional);
  } finally {
    if (saved === null) localStorage.removeItem("lang");
    else localStorage.setItem("lang", saved);
  }
});

async function runSfc(result: string, output: string) {
  vi.mocked(api.healthRun).mockResolvedValueOnce({ kind: "sfc", label: "SFC /scannow", result, output });
  render(<HealthCheck admin />);
  const card = screen.getByText("SFC /scannow", { selector: "span" }).closest(".card") as HTMLElement;
  fireEvent.click(within(card).getByRole("button"));
  const log = (await screen.findByText("Laufendes Protokoll")).closest(".card") as HTMLElement;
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

async function runChecks(sequence: [string, string][]) {
  const { container } = render(<HealthCheck admin />);
  for (const [label, result] of sequence) {
    vi.mocked(api.healthRun).mockResolvedValueOnce({ kind: "", label, result, output: "" });
    const card = screen.getByText(label, { selector: "span" }).closest(".card") as HTMLElement;
    const button = within(card).getByRole("button") as HTMLButtonElement;
    fireEvent.click(button);
    await waitFor(() => expect(button.disabled).toBe(false));
  }
  return container.querySelector(".status-banner")?.textContent;
}

it("clears the old CheckHealth finding once a repair is confirmed by a clean scan", async () => {
  expect(await runChecks([
    ["DISM CheckHealth", "corrupt"], ["DISM RestoreHealth", "repaired"], ["SFC /scannow", "clean"],
    ["DISM ScanHealth", "clean"], ["DISM ComponentCleanup", "clean"],
  ])).not.toMatch(/RestoreHealth/);
});

it.each([
  ["the repair failed", "error", "clean"],
  ["the scan still finds corruption", "repaired", "corrupt"],
  ["the scan is inconclusive", "repaired", "unknown"],
])("keeps the CheckHealth finding when %s", async (_, restore, scan) => {
  expect(await runChecks([
    ["DISM CheckHealth", "corrupt"], ["DISM RestoreHealth", restore], ["SFC /scannow", "clean"],
    ["DISM ScanHealth", scan], ["DISM ComponentCleanup", "clean"],
  ])).toMatch(/RestoreHealth/);
});

it("does not treat a repair from before the CheckHealth finding as its fix", async () => {
  expect(await runChecks([
    ["DISM RestoreHealth", "repaired"], ["DISM CheckHealth", "corrupt"], ["SFC /scannow", "clean"],
    ["DISM ScanHealth", "clean"], ["DISM ComponentCleanup", "clean"],
  ])).toMatch(/RestoreHealth/);
});

it("runs the commands in workflow order when cards are used from top to bottom", async () => {
  vi.mocked(api.healthRun).mockClear().mockResolvedValue({ result: "clean", output: "" });
  render(<HealthCheck admin />);
  for (const button of screen.getAllByRole("button")) {
    fireEvent.click(button);
    await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  }
  expect(vi.mocked(api.healthRun).mock.calls.map(([id]) => id)).toEqual([
    "dism_check", "dism_restore", "sfc", "dism_scan", "dism_component",
  ]);
});
