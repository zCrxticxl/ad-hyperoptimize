import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { useLang, type TKey } from "../i18n";
import { engineText } from "../lib/engineText";
import { levelText, type LevelUiKey } from "../lib/processLevelText";
import {
  differences, type Measurement, choices, CUSTOM, COMBINE, estimate, preselected, resetKeys, savedSelection, saveSelection,
  type Group, type LevelResult, type LevelScan,
} from "../lib/processLevels";
import { Badge, Card, ErrorBanner, Spinner } from "./ui";

const LEVELS = [1, 2, 3, 4, 5];
/** Entries people notice most come first in the preview. */
const IMPACT = ["bluetooth", "notifications", "printing", "search", COMBINE, "devices", "clipboard", "contacts", "scanner",
  "discovery", "autoplay", "compatibility", "widgets", "insider", "telemetry", "remote_registry", "media_sharing"];
const impact = (id: string) => { const i = IMPACT.indexOf(id); return i < 0 ? IMPACT.length : i; };
const resultOrder = (r: LevelResult) => r.status !== "failed" ? 2 : r.partial ? 1 : 0;
const gb = (mb: number) => `${(mb / 1024).toFixed(1)} GB`;
const list = { margin: 0, paddingLeft: 20, lineHeight: 1.6, fontSize: 13 } as const;

/** Result of closing programs, shared with the process list. */
export function StillOpen({ groups, onDone }: { groups: Group[]; onDone: () => void }) {
  const { lang } = useLang();
  const { x } = levelText(lang);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  if (!groups.length) return null;
  const force = async () => {
    setBusy(true); setError("");
    try {
      const { results } = await api.procClose(groups.flatMap((g) => g.closable), true);
      const failed = results.filter((r) => r.status !== "closed");
      if (failed.length) setError(failed.map((r) => `${r.name ?? r.pid}: ${engineText(r.error ?? "", lang)}`).join("\n"));
      else onDone();
    } catch (e) { setError(engineText(String(e), lang)); }
    finally { setBusy(false); }
  };
  return (
    <div className="warn-banner" style={{ marginTop: 10 }}>
      {x("stillOpen", { list: groups.map((g) => g.label).join(", ") })}{" "}
      <b>{x("forceWarn")}</b>{" "}
      <button className="btn small ghost" disabled={busy} onClick={force}>{busy ? <Spinner /> : x("force")}</button>
      <ErrorBanner msg={error} />
    </div>
  );
}

/** Close programs politely and report the ones that stay open. */
export async function closeGroups(groups: Group[]) {
  const { results } = await api.procClose(groups.flatMap((g) => g.closable), false);
  const open = new Set(results.filter((r) => r.status === "running").map((r) => r.pid));
  const failed = results.filter((r) => r.status === "failed" || r.status === "refused");
  const left = new Set([...open, ...failed.map((r) => r.pid)]);
  return {
    closed: groups.filter((g) => !g.closable.some((p) => left.has(p.pid))),
    stillOpen: groups.map((g) => ({ ...g, closable: g.closable.filter((p) => open.has(p.pid)) })).filter((g) => g.closable.length),
    failed,
  };
}

function Report({ before, after }: { before: Measurement; after: Measurement }) {
  const { lang } = useLang();
  const { x } = levelText(lang);
  const { onlyBefore, onlyAfter, differentUptime } = differences(before, after);
  const row = (label: string, a: number, b: number, unit = "") => {
    const delta = Number((b - a).toFixed(1));
    return <tr><th scope="row">{label}</th><td>{a}{unit}</td><td>{b}{unit}</td>
      <td>{delta > 0 ? "+" : ""}{delta}{unit}</td></tr>;
  };
  return <div style={{ fontSize: 13, marginBottom: 12 }}>
    <table className="tbl">
      <thead><tr><th>{x("report")}</th><th>{x("prior")}</th><th>{x("later")}</th><th>{x("difference")}</th></tr></thead>
      <tbody>
        {row(x("total"), before.processes, after.processes)}
        {row("svchost.exe", before.svchost, after.svchost)}
        {row("RAM", before.usedMb, after.usedMb, " MB")}
        {row("CPU (%)", before.cpu, after.cpu)}
        {row(x("uptime"), Math.floor(before.uptime / 60), Math.floor(after.uptime / 60))}
      </tbody>
    </table>
    <p className="muted">{x("context")}</p>
    {!!(onlyBefore.length || onlyAfter.length) && <b>{x("different")}</b>}
    {!!onlyBefore.length && <div>{x("onlyBefore")}: {onlyBefore.join(", ")}</div>}
    {!!onlyAfter.length && <div>{x("onlyAfter")}: {onlyAfter.join(", ")}</div>}
    {differentUptime && <div>{x("unequal")}</div>}
  </div>;
}

export function ProcessLevels({ scan, groups, admin, reload, scanning, mode, requestExpert }: {
  mode: "beginner" | "expert"; requestExpert?: (label: string) => boolean;
  scan: LevelScan | null; groups: Group[]; admin: boolean; scanning: boolean; reload: () => Promise<void>;
}) {
  const { t, lang } = useLang();
  const { x, entry } = levelText(lang);
  const [level, setLevel] = useState<number | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [programs, setPrograms] = useState<Group[]>([]);
  useEffect(() => {
    if (mode === "beginner" && level !== null && level > 2) setLevel(null);
  }, [level, mode]);
  const [closing, setClosing] = useState<Set<string>>(new Set());
  const [restorePoint, setRestorePoint] = useState(true);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [outcome, setOutcome] = useState<{ rows: LevelResult[]; closed: Group[]; stillOpen: Group[]; undo?: boolean } | null>(null);
  const [measureError, setMeasureError] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (!outcome) return;
    heading.current?.focus({ preventScroll: true });
    heading.current?.scrollIntoView?.({ block: "start" });
  }, [outcome]);
  const [starting, setStarting] = useState(false);
  const uptime = scan?.active.uptime;
  useEffect(() => {
    const remaining = 300 - (uptime ?? 300);
    setStarting(remaining > 0);
    if (remaining <= 0) return;
    const timer = window.setTimeout(() => setStarting(false), remaining * 1000);
    return () => window.clearTimeout(timer);
  }, [uptime, scan?.now.time]);
  const [progress, setProgress] = useState(-1);
  useEffect(() => {
    if (!busy) { setProgress(-1); return; }
    let live = true;
    const timer = window.setInterval(() => {
      void api.procLevelProgress().then(n => { if (live) setProgress(n); }).catch(() => {});
    }, 500);
    return () => { live = false; window.clearInterval(timer); };
  }, [busy]);
  const measure = async () => {
    setBusy(true); setMeasureError("");
    try { await api.procLevelMeasure(); await reload(); }
    catch (e) { setMeasureError(engineText(String(e), lang)); }
    finally { setBusy(false); }
  };
  const measuring = busy && progress >= 0 && <span className="row" role="status">
    {x("measuring")} <progress max={15} value={progress} />
    <button className="btn small ghost" onClick={() => void api.procLevelProgress(true).catch(e => setError(String(e)))}>{x("skip")}</button>
  </span>;
  const preview = useRef<HTMLDivElement>(null);

  const livePrograms = useMemo(() => groups.filter((g) => g.closable.length).sort((a, b) => b.procs.length - a.procs.length), [groups]);
  const suggested = (lvl: number) => (lvl === 3 || lvl === 4 ? livePrograms.filter((g) => g.suggested) : []);
  const nameOf = (key: string) => (key.includes("|") ? scan?.starters.find((s) => s.key === key)?.label ?? key.split("|").pop()! : entry(key).name);
  const levelName = (n: number | null) => x(`level${n ?? CUSTOM}` as LevelUiKey);
  const reason = (r: { key: string; error?: string }) => {
    const e = r.error ?? "";
    if (["conflict", "newerChange"].includes(e)) return x("changedElsewhere");
    if (["unsupported", "untrusted", "verificationFailed"].includes(e)) return t(`recovery_${e}` as TKey);
    if (r.key === "widgets" && e.includes("UCPD")) return x("blocked");
    if (e.startsWith("Still needed by: ")) return x("neededBy", { list: e.slice(17) });
    if (e.startsWith("This is protected")) return x("protectedKept");
    return engineText(e, lang);
  };

  useEffect(() => { if (level !== null) preview.current?.scrollIntoView?.({ behavior: "smooth", block: "start" }); }, [level]);

  const openLevel = (n: number) => {
    if (!scan || (mode === "beginner" && n > 2 && !requestExpert?.(levelName(n)))) return;
    // Keep the exact PID/start-time pairs shown at preview time across refreshes.
    setPrograms(livePrograms);
    setMeasureError(""); setLevel(n); setSelected(preselected(scan, n, savedSelection()));
    setClosing(new Set(suggested(n).map((g) => g.key)));
    setRestorePoint(true); setConfirmed(false); setError(""); setOutcome(null);
  };
  const toggle = (set: Set<string>, key: string) => { const next = new Set(set); if (!next.delete(key)) next.add(key); return next; };

  const risky = selected.has(COMBINE) || scan?.entries.some(e => e.level === 4 && selected.has(e.id));
  const apply = async () => {
    if (!scan?.revision || scan.error || level === null || (mode === "beginner" && level > 2) || (risky && !confirmed)) return;
    const targets = programs.filter((g) => closing.has(g.key));
    setBusy(true); setError("");
    try {
      if (risky && restorePoint) await api.createRestorePoint(`AD HyperOptimize: ${levelName(level)}`);
      const keys = [...selected];
      if (level === CUSTOM) saveSelection(keys);
      const { results } = await api.procLevelApply(level, keys, true, scan.revision);
      const rows = [...results];
      let closed: Group[] = [], stillOpen: Group[] = [];
      // The settings are changed by now: a failure here must not hide their result.
      try {
        if (targets.length) {
          const done = await closeGroups(targets);
          ({ closed, stillOpen } = done);
          rows.push(...done.failed.map((r) => ({ key: r.name ?? String(r.pid), status: "failed" as const, error: r.error })));
        }
      } catch (e) {
        rows.push({ key: x("closeTitle"), status: "failed", error: String(e) });
      }
      await reload();
      setOutcome({ rows, closed, stillOpen });
      setLevel(null);
    } catch (e) { setError(engineText(String(e), lang)); await reload(); }
    finally { setBusy(false); }
  };

  const undoAll = async () => {
    if (!(scan?.canUndo ?? scan?.revision) || !window.confirm(x("undoAllConfirm"))) return;
    setBusy(true); setError(""); setMeasureError(""); setLevel(null); setOutcome(null);
    try {
      const { results } = await api.procLevelUndo(null);
      setOutcome({ rows: results, closed: [], stillOpen: [], undo: true });
    } catch (e) { setError(engineText(String(e), lang)); }
    finally { await reload(); setBusy(false); }
  };

  if (!scan) return <Card title={x("levelsTitle")}><Spinner /> <span className="muted">{x("loading")}</span></Card>;
  const active = scan.active;
  const hasActive = active.keys.length > 0;

  const rows = outcome?.rows ?? [];
  const counts = {
    failed: rows.filter(r => r.status === "failed" && !r.partial).length,
    partial: rows.filter(r => r.partial).length,
    changed: rows.filter(r => r.status === "changed" || r.status === "restored").length,
    already: rows.filter(r => r.status === "already").length,
  };
  const incomplete = counts.failed + counts.partial > 0 || !!outcome?.stillOpen.length;
  const restartResult = active.restartPending || rows.some(r => r.status === "restored"
    || ((r.status === "changed" || r.partial) && scan.entries.some(e => e.id === r.key && e.restart)));
  const renderPreview = (lvl: number) => {
    const { entries, starters, alreadyOff } = choices(scan, lvl);
    const chosen = entries.filter((e) => selected.has(e.id));
    const fresh = chosen.filter((e) => e.state === "on");
    const targets = programs.filter((g) => closing.has(g.key));
    const after = estimate(scan, selected, targets);
    const all = estimate(scan, selected, programs).processes;
    const resets = resetKeys(scan, selected);
    const loses = [...chosen].sort((a, b) => impact(a.id) - impact(b.id)).map((e) => entry(e.id).loses).filter((s): s is string => !!s);
    const restart = fresh.some((e) => e.restart) || resets.length > 0;
    const newStarters = starters.filter((s) => selected.has(s.key) && s.enabled);
    const nothing = !fresh.length && !newStarters.length && !targets.length && !resets.length;
    const kind = { startup: x("kindStartup"), task: x("kindTask"), service: x("kindService") };
    return (
      <div ref={preview} className="level-preview">
        <Card title={x("previewTitle", { level: levelName(lvl) })} style={{ marginTop: 14, borderColor: "var(--accent)" }}>
          <div className="muted" style={{ fontSize: 12, marginBottom: 10 }}>{x("nothingYet")}</div>
          <div className="row" style={{ gap: 28 }}>
            <div><div className="stat-big">{scan.now.processes}</div><div className="stat-sub">{x("before")} · {gb(scan.now.usedMb)}</div></div>
            <div aria-hidden="true" style={{ fontSize: 22 }}>→</div>
            <div><div className="stat-big" style={{ color: after.processes !== null && after.processes < scan.now.processes ? "var(--green)" : undefined }} data-testid="estimate">{after.processes === null ? x("more") : "~" + after.processes}</div><div className="stat-sub">{x("after")}{after.usedMb !== null && " · " + gb(after.usedMb)}</div></div>
          </div>
          <div className="muted" style={{ fontSize: 12, marginTop: 6 }}>
            {x("estimateNote")} {lvl >= 4 && all !== null && after.processes !== null && after.processes >= 100 && x(all < 100 ? "under100" : "over100", { n: all })}
          </div>

          <h3 style={{ fontSize: 14, margin: "16px 0 6px" }}>{x("losesTitle")}</h3>
          {loses.length ? <ul style={list}>{loses.map((s) => <li key={s}>{s}</li>)}</ul> : <div style={{ fontSize: 13 }}>{x("losesNone")}</div>}

          <h3 style={{ fontSize: 14, margin: "16px 0 6px" }}>{x("risksTitle")}</h3>
          <ul style={list}>
            <li>{x(restart ? "riskRestart" : "riskNoRestart")}</li>
            {targets.length > 0 && <li><b>{x("riskUnsaved")}</b></li>}
            {targets.length > 0 && <li>{x("riskClosed")}</li>}
            {selected.has(COMBINE) && <li>{x("riskCombine")}</li>}
            <li>{x("riskUndo")}</li>
          </ul>

          <h3 style={{ fontSize: 14, margin: "16px 0 6px" }}>{x("happensTitle")}</h3>
          {[...entries].sort((a, b) => impact(a.id) - impact(b.id)).map((e) => {
            const text = entry(e.id);
            const states = e.id === COMBINE ? [x("separate"), x("combined")] : [x("on"), x("off")];
            const checked = selected.has(e.id);
            const next = states[checked ? 1 : 0];
            const description = e.state === (checked ? "off" : "on")
              ? x("stays", { state: next }) : checked ? text.does : x("restoreState");
            const now = e.running && e.state === "off" ? x("effective") : states[e.state === "on" ? 0 : 1];
            return (
              <label key={e.id} style={{ display: "flex", gap: 10, padding: "8px 0", borderBottom: "1px solid var(--border)", cursor: "pointer" }}>
                <input disabled={busy} type="checkbox" aria-label={text.name} checked={checked} onChange={() => { setConfirmed(false); setSelected(toggle(selected, e.id)); }} />
                <span style={{ flex: 1 }}>
                  <b style={{ fontSize: 13 }}>{text.name}</b>{" "}
                  <span className="muted" style={{ fontSize: 12 }}>{now} → {next}</span>
                  <span className="muted" style={{ display: "block", fontSize: 12 }}>{description}</span>
                  {e.reason && <span style={{ display: "block", fontSize: 12, color: "var(--yellow)" }}>{x(e.reason)}{lvl === CUSTOM && savedSelection().includes(e.id) && checked && " · " + t("procSavedChoice")}</span>}
                </span>
                <span className="muted" style={{ fontSize: 12, textAlign: "right", whiteSpace: "nowrap" }}>
                  {e.running && !e.procs ? "" : e.procs ? x("saves", { n: e.procs }) : x("idle")}{e.memMb > 0 && <><br />{e.memMb} MB</>}
                </span>
              </label>
            );
          })}
          {starters.map((s) => (
            <label key={s.key} style={{ display: "flex", gap: 10, padding: "8px 0", borderBottom: "1px solid var(--border)", cursor: "pointer" }}>
              <input disabled={busy} type="checkbox" aria-label={s.label} checked={selected.has(s.key)} onChange={() => setSelected(toggle(selected, s.key))} />
              <span style={{ flex: 1 }}>
                <b style={{ fontSize: 13 }}>{s.label}</b>{" "}
                <span className="muted" style={{ fontSize: 12 }}>{kind[s.kind]}: {x(s.enabled ? "startsItself" : "startsManual")} → {x(selected.has(s.key) ? "startsManual" : "startsItself")}</span>
              </span>
            </label>
          ))}
          {alreadyOff.length > 0 && <div className="muted" style={{ fontSize: 12, marginTop: 8 }}>{x("alreadyOff", { list: alreadyOff.map((e) => entry(e.id).name).join(", ") })}</div>}

          {lvl >= 3 && programs.length > 0 && (
            <>
              <div className="row" style={{ margin: "16px 0 4px", justifyContent: "space-between" }}>
                <h3 style={{ fontSize: 14, margin: 0 }}>{x("closeTitle")}</h3>
                <span className="row">
                  <button className="btn small ghost" disabled={busy} onClick={() => setClosing(new Set(programs.map((g) => g.key)))}>{x("closeAll")}</button>
                  <button className="btn small ghost" disabled={busy} onClick={() => setClosing(new Set())}>{x("closeNone")}</button>
                </span>
              </div>
              <div className="muted" style={{ fontSize: 12 }}>{x("closeHint")}</div>
              {targets.some((g) => !g.suggested) && <div style={{ fontSize: 12, color: "var(--yellow)" }}>{x("closeAllWarn")}</div>}
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: "4px 14px", marginTop: 6 }}>
                {programs.map((g) => (
                  <label key={g.key} title={g.procs[0].path} style={{ display: "flex", gap: 8, fontSize: 13, cursor: "pointer" }}>
                    <input disabled={busy} type="checkbox" aria-label={g.label} checked={closing.has(g.key)} onChange={() => setClosing(toggle(closing, g.key))} />
                    <span style={{ flex: 1 }}>{g.label}</span>
                    <span className="muted" style={{ fontSize: 12 }}>{g.closable.length} · {g.memMb} MB</span>
                  </label>
                ))}
              </div>
            </>
          )}

          {resets.length > 0 && (
            <>
              <h3 style={{ fontSize: 14, margin: "16px 0 4px" }}>{x("resetTitle")}</h3>
              <div className="muted" style={{ fontSize: 12 }}>{x("resetHint")}</div>
              <ul style={list}>{resets.map((k) => <li key={k}>{nameOf(k)}</li>)}</ul>
            </>
          )}

          <div style={{ marginTop: 16, display: "grid", gap: 8, fontSize: 13 }}>
            {risky && (
              <>
                <label><input disabled={busy} type="checkbox" checked={restorePoint} onChange={(e) => setRestorePoint(e.target.checked)} /> {x("restorePoint")}</label>
                <label><input disabled={busy} type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} /> <b>{x("ultraConfirm")}</b></label>
              </>
            )}
            {nothing && <span className="muted">{x("nothingSelected")}</span>}
          </div>
          <div className="level-summary">
            <div role="status" className="row">
              <span>{t("levelChanges")} <b>{fresh.length + newStarters.length + resets.length}</b></span>
              <span>{t("levelClose")} <b>{targets.length}</b></span>
              <span>{t(restart ? "hcReboot_restart" : "levelNoRestart")}</span>
              <span>{t("levelEstimate")} <b>{after.processes == null ? "—" : "~" + after.processes}</b></span>
            </div>
            <div className="row">
              <button className="btn" disabled={!scan.revision || !!scan.error || scanning || !admin || busy || nothing || (risky && !confirmed)} onClick={apply}>{busy ? <Spinner /> : x("apply")}</button>
              <button className="btn ghost" disabled={busy} onClick={() => setLevel(null)}>{t("cancel")}</button>
              {measuring || (busy && <span className="muted">{x("applying")}</span>)}
            </div>
          </div>
        </Card>
      </div>
    );
  };

  return (
    <>
      <Card title={x("levelsTitle")}>
        <div className="muted" style={{ fontSize: 13, marginBottom: 12 }}>{x("levelsIntro")}</div>
        {!admin && <div className="warn-banner">{x("adminNeeded")}</div>}
        {scan.error && <ErrorBanner msg={`${x("scanFailed")} ${engineText(scan.error, lang)}`} onRetry={() => void reload()} />}
        {hasActive && (
          <div className="row" style={{ justifyContent: "space-between", padding: "10px 12px", marginBottom: 12, border: `1px solid var(--${active.partialLevel != null || incomplete ? "yellow" : "green"})`, borderRadius: 10 }}>
            <span style={{ fontSize: 13 }}>
              <b>{active.partialLevel != null
                ? x("partialTitle", { level: levelName(active.partialLevel) })
                : x("activeTitle", { level: levelName(active.level) })}</b>
               · {x("current", { n: scan.now.processes })}
              {active.restartPending && <span className="muted" style={{ display: "block", fontSize: 12 }}>{x("afterRestart")}</span>}
            </span>
            <button className="btn small ghost" disabled={!(scan.canUndo ?? scan.revision) || scanning || busy || !admin} onClick={undoAll}>{x("undoAll")}</button>
          </div>
        )}
        {hasActive && !active.restartPending && active.baseline && <>
          {active.result && <Report before={active.baseline} after={active.result} />}
          <div className="row" style={{ marginBottom: 12 }}>
            <button className="btn small" disabled={busy || scanning || level !== null} onClick={measure}>{x("measure")}</button>
            {starting && <span className="muted">{x("early")}</span>}
            {level === null && measuring}
            <ErrorBanner msg={measureError} onRetry={!busy && !scanning && level === null ? measure : undefined} />
          </div>
        </>}
        <div className="level-options">
          {LEVELS.map((n) => {
            const pre = preselected(scan, n, savedSelection());
            const after = estimate(scan, pre, suggested(n)).processes;
            return (
              <button
                key={n} type="button" className="card" aria-pressed={level === n} disabled={!scan.revision || !!scan.error || busy || scanning}
                onClick={() => openLevel(n)}
                style={{ textAlign: "left", cursor: "pointer", color: "var(--text)", font: "inherit", padding: 14, borderColor: level === n ? "var(--accent)" : undefined }}
              >
                <b>{levelName(n)}</b>{" "}
                {active.level === n && hasActive && <Badge cls={incomplete || active.partialLevel != null ? "risk-Medium" : "risk-Low"}>{x("activeLevel")}</Badge>}
                {mode === "beginner" && n > 2 ? <span className="muted" style={{ display: "block" }}>{t("expertAvailable")}</span> : n === 4 && <span style={{ display: "block", fontSize: 11, color: "var(--yellow)" }}>{x("expert")}</span>}
                <span className="muted" style={{ display: "block", fontSize: 12, margin: "6px 0" }}>{x(`desc${n}` as LevelUiKey)}</span>
                <span style={{ fontSize: 12 }}>{n === CUSTOM ? x("open") : after === null ? x("more") : after === scan.now.processes ? x("noChange") : x("about", { n: after })}</span>
              </button>
            );
          })}
        </div>
        <ErrorBanner msg={level === null ? error : ""} />
      </Card>

      {level !== null && (mode === "expert" || level <= 2) && renderPreview(level)}
      {level !== null && <ErrorBanner msg={error} />}

      {outcome && (
        <Card style={{ marginTop: 14 }}>
          <h2 className="card-title" ref={heading} tabIndex={-1}>{x("resultTitle")}</h2>
          <div className={incomplete ? "warn-banner" : undefined} role="status" style={{ fontSize: 13 }}>
            <b>{x("summary", counts)}</b>
            {counts.partial > 0 && <div>{x("partialHint")}</div>}
            {outcome.undo && incomplete && <div>{x("undoPartial")}</div>}
            {restartResult && <div>{x(outcome.undo && !incomplete ? "undone" : "restartNow")}</div>}
            {!restartResult && counts.changed > 0 && !scan.error && <div>{x("riskNoRestart")}</div>}
          </div>
          <ul style={{ ...list, marginTop: 8 }}>
            {[...rows].sort((a, b) => resultOrder(a) - resultOrder(b)).map((r) => (
              <li key={r.key}>
                {nameOf(r.key)}:{" "}
                <span style={{ color: r.status === "failed" ? "var(--yellow)" : r.status === "already" ? "var(--muted)" : "var(--green)" }}>
                  {r.partial ? x("stPartial") : r.status === "changed" && scan.entries.some(e => e.id === r.key && e.running) ? x("effective") : x(({ changed: "stChanged", already: "stAlready", restored: "stRestored", failed: "stFailed" } as const)[r.status])}
                </span>
                {r.status === "failed" && r.error && <> ({reason(r)})</>}
              </li>
            ))}
            {outcome.closed.map((g) => <li key={g.key}>{g.label}: <span style={{ color: "var(--green)" }}>{x("stClosed")}</span></li>)}
          </ul>
          <StillOpen groups={outcome.stillOpen} onDone={() => { setOutcome({ ...outcome, closed: [...outcome.closed, ...outcome.stillOpen], stillOpen: [] }); void reload(); }} />
        </Card>
      )}
    </>
  );
}
