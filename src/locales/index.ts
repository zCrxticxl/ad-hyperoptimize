import * as es from "./es";
import * as fr from "./fr";
import * as pt from "./pt";
import * as pl from "./pl";
import * as ru from "./ru";
import * as tr from "./tr";
import * as sv from "./sv";
import type { Lang } from "../i18n";

/** Languages kept in their own file. German and English live next to the code. */
export const LOCALES = { es, fr, pt, pl, ru, tr, sv };

export const localeOf = (lang: Lang) => (lang === "de" || lang === "en" ? undefined : LOCALES[lang]);
