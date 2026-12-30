import React from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import PrivacyCenter from "../src/pages/PrivacyCenter";
import { api } from "../src/api";

vi.mock("../src/api", () => ({
  api: { privacyScan: vi.fn(), privacyApply: vi.fn(), privacyRevert: vi.fn(), openWindowsSettings: vi.fn() },
}));

const row = { name: "test", category: "Windows AI & tracking", risk: "Low", description: "test", native: true, applied: false, canRevert: false };
const rows = [
  { ...row, id: "prv_tailored_off", partial: true },
  { ...row, id: "prv_system_ai_off", blocked: "unsupported" },
  { ...row, id: "prv_search_work_off", blocked: "managed" },
  { ...row, id: "prv_search_msa_off", blocked: "unreadable" },
  { ...row, id: "prv_ink_personalization_off", risk: "High", individual: true },
  { ...row, id: "prv_language_list_off", applied: true },
  { ...row, id: "prv_speech_off", canRevert: true, captured: true, applied: true },
  { ...row, id: "prv_telemetry_basic", category: "Telemetry", native: false },
];
beforeEach(() => {
  vi.mocked(api.privacyScan).mockResolvedValue({ tweaks: rows });
  vi.mocked(api.privacyApply).mockResolvedValue({ ok: true });
  vi.mocked(api.privacyRevert).mockResolvedValue({ ok: true });
  vi.spyOn(window, "confirm").mockReturnValue(true);
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); vi.resetAllMocks(); });

it("shows incomplete states, excludes blocked items from the score and respects the category", async () => {
  render(<PrivacyCenter admin />);
  expect(await screen.findByText("Teilweise")).toBeTruthy();
  expect(screen.getByText("2/5")).toBeTruthy();
  for (const name of [/Text- und Bildgenerierung/, /Schulkonto/, /Microsoft-Konto/, /Sprachliste/]) {
    expect((screen.getByRole("switch", { name }) as HTMLButtonElement).disabled).toBe(true);
  }
  fireEvent.click(screen.getByRole("button", { name: /Windows-KI & Tracking/ }));
  fireEvent.click(screen.getByRole("button", { name: /Empfehlung anwenden/ }));
  await waitFor(() => expect(api.privacyScan).toHaveBeenCalledTimes(2));
  expect(vi.mocked(api.privacyApply).mock.calls).toEqual([["prv_tailored_off"]]);
  expect(api.openWindowsSettings).not.toHaveBeenCalled();
});

it("requires a separate decision for learned words and never runs deletion in bulk", async () => {
  render(<PrivacyCenter admin />);
  const dict = await screen.findByRole("switch", { name: /Wörterbuch/ });
  vi.mocked(window.confirm).mockReturnValueOnce(false);
  fireEvent.click(dict);
  expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining("gelernte Wörter"));
  expect(api.privacyApply).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: /Empfehlung.*anwenden/ }));
  await waitFor(() => expect(api.privacyScan).toHaveBeenCalledTimes(2));
  expect(vi.mocked(api.privacyApply).mock.calls).toEqual([["prv_tailored_off"], ["prv_telemetry_basic"]]);
  expect(api.openWindowsSettings).not.toHaveBeenCalled();
});

it("uses the saved restore token flow and rechecks the status", async () => {
  render(<PrivacyCenter admin />);
  fireEvent.click(await screen.findByRole("switch", { name: /Online-Spracherkennung/ }));
  await waitFor(() => expect(api.privacyScan).toHaveBeenCalledTimes(2));
  expect(api.privacyRevert).toHaveBeenCalledWith("prv_speech_off");
});

it("takes the user to the Windows delete action without changing any settings", async () => {
  render(<PrivacyCenter admin={false} />);
  await screen.findByText("Teilweise");
  fireEvent.click(screen.getByRole("button", { name: /Diagnose und Feedback öffnen/ }));
  await waitFor(() => expect(api.openWindowsSettings).toHaveBeenCalledWith("privacy-feedback"));
  expect(api.privacyApply).not.toHaveBeenCalled();
  expect(api.privacyRevert).not.toHaveBeenCalled();
});

it("retains a failed change message after reading Windows again", async () => {
  vi.mocked(api.privacyApply).mockRejectedValueOnce(new Error("Access denied"));
  render(<PrivacyCenter admin />);
  fireEvent.click(await screen.findByRole("switch", { name: /Personalisierte Angebote/ }));
  await waitFor(() => expect(api.privacyScan).toHaveBeenCalledTimes(2));
  expect((await screen.findByRole("alert")).textContent).toContain("Access denied");
});

it("offers restoration for incomplete saved changes instead of taking a second backup", async () => {
  vi.mocked(api.privacyScan).mockResolvedValueOnce({ tweaks: [{...rows[0], captured:true, canRevert:true}] });
  render(<PrivacyCenter admin />);
  fireEvent.click(await screen.findByRole("button", { name: /Vorherige Änderung zurücknehmen/ }));
  await waitFor(() => expect(api.privacyRevert).toHaveBeenCalledWith("prv_tailored_off"));
  expect(api.privacyApply).not.toHaveBeenCalled();
});

it("asks before applying low-risk individual controls", async () => {
  vi.mocked(api.privacyScan).mockResolvedValueOnce({ tweaks: [{...rows[0], individual:true, partial:false}] });
  vi.mocked(window.confirm).mockReturnValueOnce(false);
  render(<PrivacyCenter admin />);
  fireEvent.click(await screen.findByRole("switch"));
  expect(window.confirm).toHaveBeenCalledOnce();
  expect(api.privacyApply).not.toHaveBeenCalled();
});

it("offers both completion and reset for a partially applied legacy control", async () => {
  vi.mocked(api.privacyScan).mockResolvedValueOnce({ tweaks: [{...rows[7], partial:true, canRevert:true}] });
  render(<PrivacyCenter admin />);
  expect(await screen.findByText("Teilweise")).toBeTruthy();
  expect(screen.getByRole("switch")).toHaveProperty("disabled", false);
  fireEvent.click(screen.getByRole("button", { name: "Zurücksetzen" }));
  await waitFor(() => expect(api.privacyRevert).toHaveBeenCalledWith("prv_telemetry_basic"));
});
