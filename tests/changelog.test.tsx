import React from "react";
import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

vi.mock("../src/i18n", async importOriginal => ({
  ...await importOriginal<typeof import("../src/i18n")>(),
  useLang: () => ({ lang: "en", setLang: vi.fn(), t: (key: string) => key }),
}));
import Changelog, { CURRENT_VERSION } from "../src/pages/Changelog";
import { version } from "../package.json";

it("lists the packaged version first and renders bold text without markers", () => {
  const { container } = render(<Changelog />);
  expect(CURRENT_VERSION).toBe(version);
  expect(screen.getByText("Process levels:", { selector: "b" })).toBeTruthy();
  expect(container.textContent).not.toContain("**");
});