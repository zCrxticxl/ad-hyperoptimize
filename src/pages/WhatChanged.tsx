import React, { useEffect, useRef, useState } from "react";
import GuardCard from "../components/GuardCard";
import { api } from "../api";
import type { ChangeEvent, ChangeReport } from "../api";
import { Badge, Card, Spinner } from "../components/ui";
import { TKey, useLang } from "../i18n";
import { localizeJournalName, localizeTweak } from "../localize";

const DAY = 86_400_000;
const ICONS: Record<ChangeEvent["kind"], string> = {
  gpuDriver: "🖼️", driver: "💿", update: "🔄", app: "📦", startup: "🚦", setting: "⚙️", journal: "⚡",
};
/** The usual causes of a sudden change; everything else is worth a look later. */
const CHECK_FIRST = new Set<ChangeEvent["kind"]>(["gpuDriver", "update"]);

/** Value for a datetime-local input, which has no time zone. */
export const toLocalInput = (ms: number) => {
  const d = new Date(ms - new Date(ms).getTimezoneOffset() * 60_000);
  return d.toISOString().slice(0, 16);
};

export default function WhatChanged({ go }: { go: (id: string, target?: string) => void }) {
  const { t, lang } = useLang();
  const [since, setSince] = useState(() => Date.now() - DAY);
  const [report, setReport] = useState<ChangeReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const revision = useRef(0);

  const load = async (from: number) => {
    const rev = ++revision.current;
    setSince(from); setLoading(true); setError("");
    try {
      const next = await api.changesReport(from);
      if (rev === revision.current) setReport(next);
    } catch (e) {
      if (rev === revision.current) { setReport(null); setError(String(e)); }
    } finally { if (rev === revision.current) setLoading(false); }
  };
  useEffect(() => { void load(since); return () => { revision.current++; }; }, []);

  const act = async (id: string, work: () => Promise<{ ok: boolean; text: string } | null>, reload = true) => {
    if (busy) return;
    setBusy(id); setNote(null);
    let result: { ok: boolean; text: string } | null = null;
    try { result = await work(); }
    catch (e) { result = { ok: false, text: String(e) }; }
    if (reload) await load(since);
    setNote(result); setBusy(null);
  };

  const markGood = () => act("good", async () => {
    await api.changesMarkGood();
    return { ok: true, text: t("wcGoodSaved") };
  });

  const detailNames = (e: ChangeEvent) => e.details.map((d, i) => localizeJournalName(d, t, lang, e.detailIds?.[i]));
  const undo = (e: ChangeEvent) => {
    if (!window.confirm(`${t("wcUndoConfirm")}\n\n${detailNames(e).join("\n")}`)) return;
    void act(e.key, async () => {
      const { results } = await api.recoveryUndo(e.key);
      const ok = results.every(r => r.ok);
      return { ok, text: t(ok ? "wcUndone" : "wcUndoPartial") };
    });
  };

  const toggleStartup = (e: ChangeEvent) => act(e.key, async () => {
    const cut = e.key.indexOf("|");
    await api.startupToggle(e.key.slice(0, cut), e.key.slice(cut + 1), e.after !== "on");
    return null;
  });

  const open = (e: ChangeEvent, work: () => Promise<unknown>, hint?: string) => act(e.key, async () => {
    await work();
    return hint ? { ok: true, text: hint } : null;
  }, false);

  const action = (e: ChangeEvent): [string, () => void] | null => {
    switch (e.kind) {
      case "journal": return [t("wcActUndo"), () => undo(e)];
      case "startup": {
        // Only the newest state of an entry can be switched.
        const latest = report?.events.find(x => x.kind === "startup" && x.key === e.key);
        if (e.after === null || !e.current || latest !== e) return null;
        return [t(e.after === "on" ? "wcActStartupOff" : "wcActStartupOn"), () => void toggleStartup(e)];
      }
      case "gpuDriver":
      case "driver": return [t("wcActDriver"), () => void open(e, api.driversOpenDevmgr, t("wcDriverHint"))];
      case "update": return [t("wcActUpdate"), () => void open(e, () => api.openWindowsSettings("windowsupdate-history"))];
      case "app": return e.after === null ? null : [t("wcActApp"), () => go("uninstaller")];
      case "setting": return [t("wcActSetting"), () => go("optimize", e.key)];
    }
  };

  const value = (e: ChangeEvent, v: string) => {
    if (e.kind === "startup") return t(v === "on" ? "wcOn" : "wcOff");
    if (e.kind === "setting") return v === "applied" ? t("wcActive") : v === "partial" ? t("wcPartly") : v === "not_applied" ? t("wcNotSet") : v;
    return v;
  };
  const summary = (e: ChangeEvent) => {
    if (e.kind === "journal") return detailNames(e).join(", ");
    if (e.kind === "update") return t(e.after === null ? "wcRemoved" : "wcInstalled");
    if (e.after === null) return t("wcRemoved");
    if (e.before === null) return [t(e.kind === "startup" ? "wcNew" : "wcInstalled"), value(e, e.after)].filter(Boolean).join(" · ");
    return `${value(e, e.before) || "?"} → ${value(e, e.after) || "?"}`;
  };

  const time = (ms: number) => new Date(ms).toLocaleTimeString(lang, { hour: "2-digit", minute: "2-digit" });
  const short = (ms: number) => new Date(ms).toLocaleString(lang, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const day = (ms: number) => new Date(ms).toLocaleDateString(lang, { weekday: "long", day: "numeric", month: "long" });
  const when = (e: ChangeEvent) => e.date === null
    ? t("wcBetween").replace("{a}", short(e.from)).replace("{b}", short(e.to))
    : e.dayOnly ? "" : time(e.date);

  const days: { label: string; events: ChangeEvent[] }[] = [];
  for (const e of report?.events ?? []) {
    const label = day(e.date ?? e.to);
    if (days[days.length - 1]?.label === label) days[days.length - 1].events.push(e);
    else days.push({ label, events: [e] });
  }
  const lastGood = report?.good[report.good.length - 1];
  const blocked = loading || !!busy;

  return (
    <>
      <h1 className="page-title">{t("navWhatChanged")}</h1>
      <div className="page-sub">{t("wcSub")}</div>

      {report && !loading && <GuardCard go={go} blocked={blocked}
        run={work => void act("guard", async () => { await work(); return null; })} />}

      <Card style={{ marginBottom: 14 }}>
        <div className="row" style={{ gap: 8, flexWrap: "wrap", alignItems: "center" }}>
          <label className="row" style={{ gap: 8, alignItems: "center" }}>
            {t("wcSince")}
            <input type="datetime-local" className="select" disabled={blocked}
              value={toLocalInput(since)} max={toLocalInput(Date.now())}
              onChange={ev => { const ms = new Date(ev.target.value).getTime(); if (ms > 0 && ms <= Date.now()) void load(ms); }} />
          </label>
          {([["wcYesterday", 1], ["wc3Days", 3], ["wcWeek", 7]] as [TKey, number][]).map(([key, n]) => (
            <button key={key} className="btn small ghost" disabled={blocked} onClick={() => void load(Date.now() - n * DAY)}>{t(key)}</button>
          ))}
          {lastGood !== undefined && (
            <button className="btn small ghost" disabled={blocked} onClick={() => void load(lastGood)}>✔ {t("wcLastGood")}: {short(lastGood)}</button>
          )}
          <button className="btn small" style={{ marginLeft: "auto" }} title={t("wcMarkGoodHint")} disabled={blocked} onClick={() => void markGood()}>
            {busy === "good" ? <Spinner /> : "👍"} {t("wcMarkGood")}
          </button>
        </div>
      </Card>

      {error && <div role="alert" className="warn-banner">{error}</div>}
      {note && <div role="status" className="warn-banner" style={{ borderColor: note.ok ? "var(--green)" : "var(--red)", color: note.ok ? "var(--green)" : "var(--red)", background: "transparent" }}>{note.text}</div>}
      {loading && <p><Spinner /> <span className="muted">{t("wcLoading")}</span></p>}

      {report && !loading && (
        <>
          {report.errors.length > 0 && <div className="warn-banner">{t("wcIncomplete")} {report.errors.join("; ")}</div>}
          <p><b>{report.events.length ? t("wcCount").replace("{n}", String(report.events.length)) : t("wcEmpty")}</b></p>
          {days.map(d => (
            <Card key={d.label} title={d.label} style={{ marginBottom: 14 }}>
              {d.events.map((e, i) => {
                const button = action(e);
                const name = e.kind === "setting" ? localizeTweak({ id: e.key, name: e.name, description: "" }, lang).name : e.details.length === 1 && e.details[0] === e.name ? detailNames(e)[0] : localizeJournalName(e.name, t);
                return (
                  <div className="finding-row" key={`${e.kind}|${e.key}|${e.to}|${i}`}>
                    <span aria-hidden="true" style={{ fontSize: 20 }}>{ICONS[e.kind]}</span>
                    <div className="finding-copy" style={{ flex: 1 }}>
                      <b>{name} {CHECK_FIRST.has(e.kind) && <Badge cls="risk-Medium">{t("wcFirst")}</Badge>}</b>
                      <span>{[t(`wcKind_${e.kind}` as TKey), summary(e), when(e)].filter(Boolean).join(" · ")}</span>
                    </div>
                    {button && <button className="btn small ghost" disabled={blocked} onClick={button[1]}>{busy === e.key ? <Spinner /> : button[0]}</button>}
                  </div>
                );
              })}
            </Card>
          ))}
          <p className="muted" style={{ fontSize: 12 }}>{t("wcCoverage").replace("{date}", short(report.trackedSince))}</p>
        </>
      )}
    </>
  );
}
