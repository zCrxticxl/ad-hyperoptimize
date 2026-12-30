import React from "react";
import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";

vi.mock("../src/api", () => ({
  api: { scanCleanup: async () => ({ data: [
    { id: "user_temp", name: "User Temp", bytes: 0, fileCount: 0, error: "user_temp_refused" },
  ] }) },
  fmtBytes: String, fmtAge: String,
}));
vi.mock("../src/i18n", () => ({ useLang: () => ({ t: (key: string) => key, lang: "en" }) }));
import Cleanup from "../src/pages/Cleanup";

afterEach(cleanup);

it("explains why user Temp was refused and prevents selection", async () => {
  render(<Cleanup admin />);
  await screen.findByText("cleanupTempRefused");
  expect(screen.getByRole("checkbox", { name: "User Temp" })).toHaveProperty("disabled", true);
});
