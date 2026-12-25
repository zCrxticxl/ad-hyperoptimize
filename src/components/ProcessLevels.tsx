import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { useLang, type TKey } from "../i18n";
import { engineText } from "../lib/engineText";
import { levelText, type LevelUiKey } from "../lib/processLevelText";
import {
  choices, CUSTOM, COMBINE, estimate, preselected, resetKeys, savedSelection, saveSelection,
  type Group, type LevelResult, type LevelScan,
} from "../lib/processLevels";
import { Badge, Card, ErrorBanner, Spinner } from "./ui";

const LEVELS = [1, 2, 3, 4, 5];
/** Entries people notice most come first in the preview. */
const IMPACT = ["bluetooth", "notifications", "printing", "search", COMBINE, "devices", "clipboard", "contacts", "scanner",
  "discovery", "autoplay", "compatibility", "widgets", "insider", "telemetry", "remote_registry", "media_sharing"];
const impact = (id: string) => { const i = IMPACT.indexOf(id); return i < 0 ? IMPACT.length : i; };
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

export function ProcessLevels({ scan, groups, admin, reload, scanning }: {
  scan: LevelScan | null; groups: Group[]; admin: boolean; scanning: boolean; reload: () => Promise<void>;
}) {
  const { t, lang } = useLang();
  const { x, entry } = levelText(lang);
  const [level, setLevel] = useState<number | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [closing, setClosing] = useState<Set<string>>(new Set());
  const [restorePoint, setRestorePoint] = useState(true);
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [outcome, setOutcome] = useState<{ before: number | null; rows: LevelResult[]; closed: Group[]; stillOpen: Group[]; undo?: boolean } | null>(null);
  const preview = useRef<HTMLDivElement>(null);

  const programs = useMemo(() => groups.filter((g) => g.closable.length).sort((a, b) => b.procs.length - a.procs.length), [groups]);
  const suggested = (lvl: number) => (lvl === 3 || lvl === 4 ? programs.filter((g) => g.suggested) : []);
  const nameOf = (key: string) => (key.includes("|") ? scan?.starters.find((s) => s.key === key)?.label ?? key.split("|").pop()! : entry(key).name);
  const levelName = (n: number | null) => x(`level${n ?? CUSTOM}` as LevelUiKey);
  const reason = (r: { key: string; error?: string }) => {
    const e = r.error ?? "";
    if (["conflict", "newerChange"].includes(e)) return x("changedElsewhere");
    if (["unsupported", "untrusted", "verificationFailed"].includes(e)) return t(`recovery_${e}` as TKey);
    if (e.startsWith("Still needed by: ")) return x("neededBy", { list: e.slice(17) });
    if (e.startsWith("This is protected")) return x("protectedKept");
    return engineText(e, lang);
  };

  useEffect(() => { if (level !== null) preview.current?.scrollIntoView?.({ behavior: "smooth", block: "start" }); }, [level]);

  const openLevel = (n: number) => {
    if (!scan) return;
    setLevel(n); setSelected(preselected(scan, n, savedSelection()));
    setClosing(new Set(suggested(n).map((g) => g.key)));
    setRestorePoint(true); setConfirmed(false); setError(""); setOutcome(null);
  };
  const toggle = (set: Set<string>, key: string) => { const next = new Set(set); if (!next.delete(key)) next.add(key); return next; };

  const apply = async () => {
    if (!scan || level === null) return;
    const before = scan.now.processes;
    const targets = programs.filter((g) => closing.has(g.key));
    setBusy(true); setError("");
    try {
      if (level === 4 && restorePoint) await api.createRestorePoint("AD HyperOptimize: Ultra Performance");
      const keys = [...selected];
      if (level === CUSTOM) saveSelection(keys);
      const { results } = await api.procLevelApply(level, keys, true);
      const rows = [...results];
      let closed: Group[] = [], stillOpen: Group[] = [];
      // The settings are changed by now: a failure here must not hide their result.
      try {
        if (targets.length) {
          const done = await closeGroups(targets);
          ({ closed, stillOpen } = done);
          rows.push(...done.failed.map((r) => ({ key: r.name ?? String(r.pid), status: "failed" as const, error: r.error })));
        }
      } catch (e) { setError(engineText(String(e), lang)); }
      await reload();
      setOutcome({ before, rows, closed, stillOpen });
      setLevel(null);
    } catch (e) { setError(engineText(String(e), lang)); await reload(); }
    finally { setBusy(false); }
  };

  const undoAll = async () => {
    if (!window.confirm(x("undoAllConfirm"))) return;
    setBusy(true); setError(""); setLevel(null); setOutcome(null);
    try {
      const { results } = await api.procLevelUndo(null);
      setOutcome({ before: null, rows: results, closed: [], stillOpen: [], undo: true });
    } catch (e) { setError(engineText(String(e), lang)); }
    finally { await reload(); setBusy(false); }
  };

  if (!scan) return <Card title={x("levelsTitle")}><Spinner /> <span className="muted">{x("loading")}</span></Card>;
  const active = scan.active;
  const hasActive = active.keys.length > 0;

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
      <div ref={preview}>
        <Card title={x("previewTitle", { level: levelName(lvl) })} style={{ marginTop: 14, borderColor: "var(--accent)" }}>
          <div className="muted" style={{ fontSize: 12, marginBottom: 10 }}>{x("nothingYet")}</div>
          <div className="row" style={{ gap: 28 }}>
            <div><div className="stat-big">{scan.now.processes}</div><div className="stat-sub">{x("before")} · {gb(scan.now.usedMb)}</div></div>
            <div aria-hidden="true" style={{ fontSize: 22 }}>→</div>
            <div><div className="stat-big" style={{ color: "var(--green)" }} data-testid="estimate">~{after.processes}</div><div className="stat-sub">{x("after")} · {gb(after.usedMb)}</div></div>
          </div>
          <div className="muted" style={{ fontSize: 12, marginTop: 6 }}>
            {x("estimateNote")} {lvl >= 4 && after.processes >= 100 && x(all < 100 ? "under100" : "over100", { n: all })}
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
            const now = states[e.state === "on" ? 0 : 1];
            return (
              <label key={e.id} style={{ display: "flex", gap: 10, padding: "8px 0", borderBottom: "1px solid var(--border)", cursor: "pointer" }}>
                <input type="checkbox" aria-label={text.name} checked={selected.has(e.id)} onChange={() => setSelected(toggle(selected, e.id))} />
                <span style={{ flex: 1 }}>
                  <b style={{ fontSize: 13 }}>{text.name}</b>{" "}
                  <span className="muted" style={{ fontSize: 12 }}>{now} → {states[selected.has(e.id) ? 1 : 0]}</span>
                  <span className="muted" style={{ display: "block", fontSize: 12 }}>{text.does}</span>
                  {e.reason && <span style={{ display: "block", fontSize: 12, color: "var(--yellow)" }}>{x(e.reason)}</span>}
                </span>
                <span className="muted" style={{ fontSize: 12, textAlign: "right", whiteSpace: "nowrap" }}>
                  {e.procs ? x("saves", { n: e.procs }) : x("idle")}{e.memMb > 0 && <><br />{e.memMb} MB</>}
                </span>
              </label>
            );
          })}
          {starters.map((s) => (
            <label key={s.key} style={{ display: "flex", gap: 10, padding: "8px 0", borderBottom: "1px solid var(--border)", cursor: "pointer" }}>
              <input type="checkbox" aria-label={s.label} checked={selected.has(s.key)} onChange={() => setSelected(toggle(selected, s.key))} />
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
                  <button className="btn small ghost" onClick={() => setClosing(new Set(programs.map((g) => g.key)))}>{x("closeAll")}</button>
                  <button className="btn small ghost" onClick={() => setClosing(new Set())}>{x("closeNone")}</button>
                </span>
              </div>
              <div className="muted" style={{ fontSize: 12 }}>{x("closeHint")}</div>
              {targets.some((g) => !g.suggested) && <div style={{ fontSize: 12, color: "var(--yellow)" }}>{x("closeAllWarn")}</div>}
              <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(240px, 1fr))", gap: "4px 14px", marginTop: 6 }}>
                {programs.map((g) => (
                  <label key={g.key} title={g.procs[0].path} style={{ display: "flex", gap: 8, fontSize: 13, cursor: "pointer" }}>
                    <input type="checkbox" aria-label={g.label} checked={closing.has(g.key)} onChange={() => setClosing(toggle(closing, g.key))} />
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
            {lvl === 4 && (
              <>
                <label><input type="checkbox" checked={restorePoint} onChange={(e) => setRestorePoint(e.target.checked)} /> {x("restorePoint")}</label>
                <label><input type="checkbox" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} /> <b>{x("ultraConfirm")}</b></label>
              </>
            )}
            {nothing && <span className="muted">{x("nothingSelected")}</span>}
            <div className="row">
              <button className="btn" disabled={!admin || busy || nothing || (lvl === 4 && !confirmed)} onClick={apply}>{busy ? <Spinner /> : x("apply")}</button>
              <button className="btn ghost" disabled={busy} onClick={() => setLevel(null)}>{t("cancel")}</button>
              {busy && <span className="muted">{x("applying")}</span>}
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
          <div className="row" style={{ justifyContent: "space-between", padding: "10px 12px", marginBottom: 12, border: "1px solid var(--green)", borderRadius: 10 }}>
            <span style={{ fontSize: 13 }}>
              <b>{x("activeTitle", { level: levelName(active.level) })}</b>
              {active.before && <> · {x("measured", { a: active.before.processes, b: scan.now.processes })}</>}
              {active.restartPending && <span className="muted" style={{ display: "block", fontSize: 12 }}>{x("afterRestart")}</span>}
            </span>
            <button className="btn small ghost" disabled={busy || !admin} onClick={undoAll}>{x("undoAll")}</button>
          </div>
        )}
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(180px, 1fr))", gap: 10 }}>
          {LEVELS.map((n) => {
            const pre = preselected(scan, n, savedSelection());
            const after = estimate(scan, pre, suggested(n)).processes;
            return (
              <button
                key={n} type="button" className="card" aria-pressed={level === n} disabled={busy || scanning}
                onClick={() => openLevel(n)}
                style={{ textAlign: "left", cursor: "pointer", color: "var(--text)", font: "inherit", padding: 14, borderColor: level === n ? "var(--accent)" : undefined }}
              >
                <b>{levelName(n)}</b>{" "}
                {active.level === n && hasActive && <Badge cls="risk-Low">{x("activeLevel")}</Badge>}
                {n === 4 && <span style={{ display: "block", fontSize: 11, color: "var(--yellow)" }}>{x("expert")}</span>}
                <span className="muted" style={{ display: "block", fontSize: 12, margin: "6px 0" }}>{x(`desc${n}` as LevelUiKey)}</span>
                <span style={{ fontSize: 12 }}>{n === CUSTOM ? x("open") : after === scan.now.processes ? x("noChange") : x("about", { n: after })}</span>
              </button>
            );
          })}
        </div>
        <ErrorBanner msg={level === null ? error : ""} />
      </Card>

      {level !== null && renderPreview(level)}
      {level !== null && <ErrorBanner msg={error} />}

      {outcome && (
        <Card title={x("resultTitle")} style={{ marginTop: 14 }}>
          {outcome.undo
            ? <div style={{ fontSize: 13 }}>{outcome.rows.some((r) => r.status === "failed") ? x("undoPartial") : x("undone")}</div>
            : <div style={{ fontSize: 13 }}><b>{x("measured", { a: outcome.before ?? 0, b: scan.now.processes })}</b>{active.restartPending && <> · {x("afterRestart")}</>}</div>}
          <ul style={{ ...list, marginTop: 8 }}>
            {[...outcome.rows].sort((a, b) => Number(b.status === "failed") - Number(a.status === "failed")).map((r) => (
              <li key={r.key}>
                {nameOf(r.key)}:{" "}
                <span style={{ color: r.status === "failed" ? "var(--yellow)" : r.status === "already" ? "var(--muted)" : "var(--green)" }}>
                  {x(({ changed: "stChanged", already: "stAlready", restored: "stRestored", failed: "stFailed" } as const)[r.status])}
                </span>
                {r.status === "failed" && <> ({reason(r)})</>}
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
