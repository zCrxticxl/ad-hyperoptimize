import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { Card, Spinner, Badge, Switch } from "../components/ui";
import { useLang, TKey } from "../i18n";
import { localizeCatalog } from "../localize";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

type PTweak = {
  id: string; name: string; category: string;
  description: string; risk: "Low" | "Medium" | "High"; applied: boolean; canRevert: boolean;
  retiredReason?: string | null;
  partial?: boolean;
  native?: boolean;
  machine?: boolean;
  individual?: boolean;
  captured?: boolean;
  blocked?: "unsupported" | "managed" | "unreadable" | null;
};

const RISK_CLS: Record<string, string> = { Low: "risk-Low", Medium: "risk-Medium", High: "risk-High" };

// Keys are the backend category names (privacy.rs, English); icons and display
// labels are translated here.
const CAT_ICONS: Record<string, string> = {
  "Windows AI & tracking": "◈",
  "Telemetry": "📡",
  "Advertising": "📢",
  "Search": "🔍",
  "Activity History": "📋",
  "Input": "⌨",
  "Location": "📍",
  "Feedback": "💬",
  "Network": "🌐",
};

export default function PrivacyCenter({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const tr = (de: string, en: string) => lang === "de" ? de : en;
  const blockedText = {
    unsupported: tr("Hier nicht verfügbar", "Unavailable on this PC"),
    managed: tr("Durch Richtlinie verwaltet", "Managed by policy"),
    unreadable: tr("Status nicht lesbar", "Cannot read status"),
  };

  // Translate backend category names (privacy.rs returns English names).
  const CAT_LABEL: Record<string, string> = {
    "Windows AI & tracking": tr("Windows-KI & Tracking", "Windows AI & tracking"),
    "Telemetry":        t("catTelemetrie"),
    "Advertising":      t("catWerbung"),
    "Search":           t("catSuche"),
    "Activity History": t("catAktivitaet"),
    "Input":            t("catEingabe"),
    "Location":         t("catStandort"),
    "Feedback":         t("catFeedback"),
    "Network":          t("catNetzwerk"),
  };
  const [tweaks, setTweaks]   = useState<PTweak[]>([]);
  // Retired items, only present while still active (backend filters).
  const [retired, setRetired] = useState<PTweak[]>([]);
  const requestId = useRef(0);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy]       = useState<string | null>(null);
  const [log, setLog]         = useState<string[]>([]);
  const [err, setErr]         = useState("");
  const [filter, setFilter]   = useState<string | null>(null);
  useFeatureFocus(focusId, !loading);
  const [openId, setOpenId]   = useState<string | null>(null);

  // Localized reason; the backend text is the fallback for unknown ids.
  const reason = (id: string, fallback?: string | null) => {
    const key = `wdReason_${id}`;
    const text = t(key as TKey);
    return text === key ? fallback ?? "" : text;
  };

  const push = (m: string) =>
    setLog(l => [`[${new Date().toLocaleTimeString()}] ${m}`, ...l.slice(0, 49)]);
  const fmt = (key: Parameters<typeof t>[0], name: string, warning = "") =>
    t(key).replace("{name}", name).replace("{warning}", warning);

  const refresh = () => {
    const request = ++requestId.current;
    setLoading(true);
    api.privacyScan()
      .then((r: any) => {
        if (request !== requestId.current) return;
        if (r.error) throw new Error(String(r.error));
        const loc = (tw: PTweak): PTweak => ({ ...tw, ...localizeCatalog("privacy", tw.id, tw.name, tw.description, lang) });
        setTweaks((r.tweaks ?? []).map(loc));
        setRetired((r.retired ?? []).map(loc));
      })
      .catch(e => {
        if (request !== requestId.current) return;
        setTweaks([]);
        setRetired([]);
        setErr(String(e));
      })
      .finally(() => { if (request === requestId.current) setLoading(false); });
  };

  useEffect(() => { setErr(""); refresh(); }, [lang]);
  useEffect(() => { if (focusId) setFilter(null); }, [focusId]);

  const categories = useMemo(() => [...new Set(tweaks.map(t => t.category))], [tweaks]);

  const visibleTweaks = useMemo(() =>
    filter ? tweaks.filter(t => t.category === filter) : tweaks,
    [tweaks, filter]);

  const doApply = async (tw: PTweak, refreshAfter = true) => {
    if (!admin || busy || tw.blocked || tw.captured) return;
    if ((tw.individual || (tw.native && tw.risk !== "Low")) && !window.confirm(tw.name + "\n\n" + tw.description)) return;
    setErr("");
    setBusy(tw.id);
    push(fmt("privLogApplying", tw.name));
    try {
      const res = await api.privacyApply(tw.id);
      if (res?.ok === false) push(`✘ ${fmt("privLogNotApplied", tw.name, String(res.warning ?? ""))}`);
      else if (res?.warning) push(`⚠ ${fmt("privLogAppliedWarn", tw.name, String(res.warning))}`);
      else push(`✔ ${tw.name} ${t("active")}`);
    } catch (e: any) { push(`✘ ${tw.name}: ${e}`); setErr(String(e)); }
    finally { setBusy(null); if (refreshAfter) refresh(); }
  };

  const doRevert = async (tw: PTweak) => {
    if (!admin || busy || tw.blocked || !tw.canRevert) return;
    setErr("");
    setBusy(tw.id);
    push(fmt("privLogReverting", tw.name));
    try {
      const res = await api.privacyRevert(tw.id);
      if (res?.ok === false) push(`✘ ${fmt("privLogNotReverted", tw.name, String(res.warning ?? ""))}`);
      else if (res?.warning) push(`⚠ ${fmt("privLogRevertedWarn", tw.name, String(res.warning))}`);
      else push(`↩ ${fmt("privLogReverted", tw.name)}`);
    } catch (e: any) { push(`✘ ${tw.name}: ${e}`); setErr(String(e)); }
    finally { setBusy(null); refresh(); }
  };

  const pending = visibleTweaks.filter(tw => !tw.applied && !tw.blocked && !tw.individual && !tw.captured);
  const applyAll = async () => {
    if (!admin || busy) return;
    if (!pending.length) return;
    let msg = t("privApplyAllConfirm").replace("{n}", String(pending.length));
    msg += "\n\n" + pending.map(tw => "• " + tw.name + (tw.risk !== "Low" ? " (" + tw.risk + ") " + tw.description : "")).join("\n");
    if (!window.confirm(msg)) return;
    setErr("");
    setBusy("all");
    let succeeded = 0;
    const failed: string[] = [];
    for (const tw of pending) {
      try {
        const result = await api.privacyApply(tw.id);
        if (result?.ok === false) failed.push(tw.name);
        else succeeded++;
      } catch (error) {
        failed.push(`${tw.name}: ${String(error)}`);
      }
    }
    push(t("privLogSummary").replace("{ok}", String(succeeded)).replace("{failed}", String(failed.length)));
    if (failed.length) setErr(failed.join("\n"));
    setBusy(null);
    refresh();
  };

  const counted = tweaks.filter(tw => !tw.blocked);
  const totalApplied = counted.filter(t => t.applied).length;
  // Share of the catalog that is applied, not a measured privacy score.
  const pct = counted.length > 0 ? Math.round(totalApplied / counted.length * 100) : 0;

  const openDiagnostics = async () => {
    if (busy) return;
    setBusy("diagnostics");
    setErr("");
    try { await api.openWindowsSettings("privacy-feedback"); }
    catch (e) { setErr(String(e)); }
    finally { setBusy(null); }
  };

  return (
    <>
      <h1 className="page-title">{t("privTitle")}</h1>
      <div className="page-sub">{t("privSub")}</div>

      {loading && <><Spinner /> <span className="muted">{t("privLoading")}</span></>}
      {err && <div role="alert" style={{ color: "var(--red)", marginBottom: 10, whiteSpace: "pre-line" }}>{err}
        {!loading && !tweaks.length && <button aria-label={t("refresh2")} className="btn small ghost" onClick={() => {setErr(""); refresh();}}>{t("refresh")}</button>}
      </div>}
      {!admin && <div style={{ color: "var(--yellow)", marginBottom: 10, fontSize: 13 }}>{t("adminRestart")}</div>}

      {!loading && tweaks.length > 0 && (
        <>
          {/* Score card */}
          <Card title="">
            <div style={{ display: "flex", alignItems: "center", gap: 20, flexWrap: "wrap" }}>
              <div style={{ textAlign: "center", minWidth: 90 }}>
                <div style={{
                  fontSize: 36, fontWeight: 900,
                  color: pct >= 80 ? "var(--green)" : "var(--accent)"
                }}>{totalApplied}/{counted.length}</div>
                <div className="muted" style={{ fontSize: 11 }}>{t("privScore")}</div>
              </div>
              <div style={{ flex: 1 }}>
                <div style={{ height: 10, background: "var(--border)", borderRadius: 5, overflow: "hidden" }}>
                  <div style={{
                    height: 10, borderRadius: 5, transition: "width .4s",
                    width: `${pct}%`,
                    background: pct >= 80 ? "var(--green)" : "var(--accent)",
                  }} />
                </div>
                <div className="muted" style={{ fontSize: 12, marginTop: 6 }}>
                  {totalApplied} {t("privTweaksOf")} {counted.length} {t("privTweaksActive")}
                </div>
              </div>
              <div style={{ display: "flex", gap: 8 }}>
                <button className="btn" disabled={!!busy || !admin || !pending.length} onClick={applyAll}>
                  {busy === "all" ? <Spinner /> : pending.length === 1 ? t("privApplyOne") : t("privApplyRecommended").replace("{n}", String(pending.length))}
                </button>
                <button aria-label={t("refresh2")} className="btn ghost small" onClick={() => {setErr(""); refresh();}} disabled={loading || !!busy}>{t("refresh")}</button>
              </div>
            </div>
          </Card>

          {/* Category filter chips */}
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap", margin: "12px 0" }}>
            <button
              className={`btn small ${!filter ? "" : "ghost"}`}
              onClick={() => setFilter(null)}
            >
              {t("privAll")} ({tweaks.length})
            </button>
            {categories.map(cat => {
              const count    = tweaks.filter(t => t.category === cat && t.applied).length;
              const catTotal = counted.filter(t => t.category === cat).length;
              return (
                <button
                  key={cat}
                  className={`btn small ${filter === cat ? "" : "ghost"}`}
                  onClick={() => setFilter(f => f === cat ? null : cat)}
                >
                  {CAT_ICONS[cat] ?? "○"} {CAT_LABEL[cat] ?? cat} ({count}/{catTotal})
                </button>
              );
            })}
          </div>

          {/* Tweak list */}
          <Card title={filter ? `${CAT_ICONS[filter] ?? ""} ${CAT_LABEL[filter] ?? filter}` : t("privAllTweaks")}>
            {visibleTweaks.map(tw => {
              const isBusy = busy === tw.id;
              const isOpen = openId === tw.id;
              const savedChange = tw.captured && !tw.applied && !tw.blocked;
              return (
                <div className="tweak" key={tw.id} data-focus-id={tw.id}>
                  <div className="tweak-head">
                    <span className="tweak-name" style={{ color: tw.applied ? "var(--green)" : undefined }}>
                      {tw.name}
                    </span>
                    {tw.machine && <span className="muted">{tr("Ganzer PC", "Device")}</span>}
                    {tw.blocked ? <span className="muted">{blockedText[tw.blocked]}</span> :
                      tw.partial ? <span style={{color:"var(--yellow)"}}>{tr("Teilweise", "Partial")}</span> :
                      tw.native && tw.applied && !tw.canRevert ? <span className="muted">{tr("Ohne Sicherung aktiv", "Active outside app")}</span> :
                      tw.individual && !tw.applied ? <span className="muted">{tr("Einzeln bestätigen", "Confirm separately")}</span> : null}
                    <Badge cls={RISK_CLS[tw.risk]}>{t(tw.risk === "Low" ? "riskLow" : tw.risk === "Medium" ? "riskMedium" : "riskHigh")}</Badge>
                    <button className="btn small ghost" aria-label={tr("Details zu ", "Details for ") + tw.name} aria-expanded={isOpen} onClick={() => setOpenId(isOpen ? null : tw.id)}>
                      {isOpen ? "▲" : "▼"}
                    </button>
                    {tw.partial && tw.canRevert && !savedChange && <button className="btn small ghost" disabled={!!busy || !admin || !!tw.blocked} onClick={() => doRevert(tw)}>
                      {t("optReset")}
                    </button>}
                    {savedChange ? <button className="btn small ghost" disabled={!!busy || !admin} onClick={() => doRevert(tw)}>
                      {tr("Vorherige Änderung zurücknehmen", "Undo previous change")}
                    </button> : <Switch
                      on={tw.applied}
                      partial={tw.partial}
                      label={tw.name}
                      busy={isBusy}
                      disabled={!!busy || !admin || !!tw.blocked || (tw.applied && !tw.canRevert)}
                      onChange={(next) => (next ? doApply(tw) : doRevert(tw))}
                    />}
                  </div>
                  {isOpen && (
                    <div className="tweak-detail">
                      <p>{tw.description}</p>
                      {tw.native && tw.applied && !tw.canRevert && <p>{tr("Für diese Einstellung liegt kein vorheriger Wert vor. Ändere sie bei Bedarf in Windows.", "No previous value was saved. You can change this setting in Windows.")}</p>}
                      {savedChange && <p>{tr("Die gespeicherte Änderung stimmt nicht mehr vollständig mit Windows überein. Prüfe zuerst die Wiederherstellung.", "The saved change no longer fully matches Windows. Review the previous change before reapplying.")}</p>}
                    </div>
                  )}
                </div>
              );
            })}
          </Card>
        </>
      )}

      <div className="mt" data-focus-id="diagnostic-deletion">
        <Card title={tr("Diagnosedaten bei Microsoft löschen", "Delete diagnostic data at Microsoft")}>
          <p className="muted">{tr(
            "Öffne „Diagnose und Feedback“ und bestätige unter „Diagnosedaten löschen“ mit „Löschen“. Die Anforderung gilt für diesen PC und ist nicht rückgängig zu machen. Die Sammelaktion löst sie nie aus.",
            "In Diagnostics & feedback, expand Delete diagnostic data and select Delete to send the request for this PC. This cannot be undone and is never part of Apply selection."
          )}</p>
          <button className="btn small ghost" disabled={!!busy} onClick={openDiagnostics}>{tr("Diagnose und Feedback öffnen", "Open Diagnostics & feedback")} ↗</button>
        </Card>
      </div>

      {!loading && retired.length > 0 && (
        <div className="mt">
          <Card title={`${t("wdTitle")} (${retired.length})`}>
            <div className="muted" style={{ fontSize: 12.5, marginBottom: 10 }}>{t("wdPrivacyHint")}</div>
            {retired.map(tw => (
              <div className="tweak" key={tw.id} data-focus-id={tw.id}>
                <div className="tweak-head">
                  <span className="tweak-name">{tw.name}</span>
                  <Switch
                    on
                    label={tw.name}
                    title={t("wdReset")}
                    busy={busy === tw.id}
                    disabled={!!busy || !admin || !tw.canRevert}
                    onChange={() => doRevert(tw)}
                  />
                </div>
                <div className="tweak-detail">
                  <p>{reason(tw.id, tw.retiredReason)}</p>
                  {!tw.canRevert && <p className="muted">{t("wdNoCapture")}</p>}
                </div>
              </div>
            ))}
          </Card>
        </div>
      )}

      {log.length > 0 && (
        <div className="mt">
          <Card title={t("log")}>
            <div className="mono muted" style={{ fontSize: 11, lineHeight: 1.8, maxHeight: 160, overflowY: "auto" }}>
              {log.map((l, i) => (
                <div key={i} style={{ color: l.includes("✔") ? "var(--green)" : l.includes("✘") ? "var(--red)" : undefined }}>{l}</div>
              ))}
            </div>
          </Card>
        </div>
      )}
    </>
  );
}
