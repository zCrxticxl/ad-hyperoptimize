import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { engineText } from "../src/lib/engineText";

const source = (file: string) => readFileSync(`src-tauri/src/${file}.rs`, "utf8").split("#[cfg(test)]")[0];
const strings = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].map(m => JSON.parse(`"${m[1]}"`) as string);
const STR = String.raw`"((?:[^"\\]|\\.)*)"`;
/** Product names that are the same in German. */
const SAME = new Set(["Windows Ink Workspace", "Esports / Competitive", "Streaming / OBS"]);

describe("German catalog texts", () => {
  it.each([
    ["services", new RegExp(`^\\s+reason: ${STR}`, "gm"), 13],
    ["schedtasks", new RegExp(`^\\s+\\("\\\\\\\\microsoft[^\\n]*,\\s*${STR}\\),`, "gm"), 19],
    ["ctxmenu", new RegExp(`^\\s+(?:name|desc): ${STR}`, "gm"), 26],
    ["cleanup", new RegExp(`^\\s+(?:name|note): ${STR}`, "gm"), 20],
    ["bootopt", new RegExp(`^\\s+(?:description|impact): ${STR}`, "gm"), 8],
    ["profiles", new RegExp(`^\\s+(?:name|desc): ${STR}`, "gm"), 6],
    ["softwareinstaller", new RegExp(`"desc": ${STR}`, "g"), 30],
    ["regclean", new RegExp(`"reason":\\s+${STR}`, "g"), 6],
  ] as [string, RegExp, number][])("covers every text of %s", (file, pattern, count) => {
    const found = strings(source(file), pattern);
    expect(found.length).toBeGreaterThanOrEqual(count);
    expect(found.filter(text => !SAME.has(text) && engineText(text, "de") === text)).toEqual([]);
  });

  it("keeps English and unknown texts unchanged", () => {
    expect(engineText("Legacy Fax Service", "en")).toBe("Legacy Fax Service");
    expect(engineText("something new", "de")).toBe("something new");
  });
});