import { describe, expect, it } from "vitest";
import { TRANSLATIONS } from "../src/i18n";
import { ENTRY_IDS, LEVEL_UI_KEYS, levelText } from "../src/lib/processLevelText";
import { LOCALES } from "../src/locales";
import * as changes from "../src/locales/changes";

const placeholders = (text: string) => [...text.matchAll(/\{\w+\}/g)].map(m => m[0]).sort();

describe.each(Object.keys(LOCALES) as (keyof typeof LOCALES)[])("translation %s", lang => {
  const locale = LOCALES[lang];
  const own = `changes${lang[0].toUpperCase()}${lang.slice(1)}` as "changesEs";

  it("has every text of the app with the same placeholders", () => {
    const texts: Record<string, string> = { ...locale.ui, ...changes[own] };
    const en: Record<string, string> = TRANSLATIONS.en;
    expect(Object.keys(en).filter(key => !texts[key] && en[key])).toEqual([]);
    expect(Object.keys(en).filter(key => String(placeholders(texts[key] ?? "")) !== String(placeholders(en[key])))).toEqual([]);
  });

  it("has every text of the change check", () => {
    expect(Object.keys(locale.guard).sort()).toEqual(Object.keys(changes.guardEn).sort());
  });

  it("has every text of the process levels", () => {
    const en = levelText("en");
    expect(LEVEL_UI_KEYS.filter(key => !locale.processUi[key])).toEqual([]);
    expect(LEVEL_UI_KEYS.filter(key => String(placeholders(locale.processUi[key] ?? "")) !== String(placeholders(en.x(key))))).toEqual([]);
    for (const id of ENTRY_IDS) {
      const entry = locale.processEntries[id];
      expect(entry?.name && entry.does, id).toBeTruthy();
      // A warning must not get lost in a translation.
      expect(!!entry.loses, id).toBe(!!en.entry(id).loses);
    }
  });
});
