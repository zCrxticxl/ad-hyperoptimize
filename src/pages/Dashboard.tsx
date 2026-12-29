import React, { useEffect, useState } from "react";
import { api, fmtAge } from "../api";
import { Badge, Card, RawJson, Spinner, ErrorBanner } from "../components/ui";
import { HwWarnings, HwProfileCard } from "../components/HwWarnings";
import { useLang } from "../i18n";
import { localizeFinding, localizeSummary } from "../localize";
import type { Mode } from "../App";

/** Findings whose fix is a page, not a tweak. */
const FINDING_PAGE: Record<string, string> = { heavy_startup: "startup" };

export default function Dashboard({ mode, go }: { mode: Mode; go: (p: string, target?: string) => void }) {
  const { t, lang } = useLang();
  const [analysis, setAnalysis] = useState<any | null>(null);
  const [meta, setMeta] = useState<{ time: string; fromCache: boolean } | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState(false);
  const [showAll, setShowAll] = useState(false);

  const run = async (force: boolean) => {
    setBusy(true); setErr(""); setAnalysis(null); setMeta(null);
    try {
      const env = await api.analyze(force);
      if (env.data?.error || !Array.isArray(env.data?.findings)) throw new Error(env.data?.error || t("repIncomplete"));
      setAnalysis(env.data);
      setMeta({ time: env.time, fromCache: env.fromCache });
    }
    catch (error: any) { setErr(String(error)); }
    finally { setBusy(false); }
  };

  useEffect(() => { run(false); }, []);

  const score = analysis?.healthScore ?? null;
  const incomplete = !!analysis && (!!analysis.incompleteSections?.length || score === null);
  const tone = score === null ? "neutral" : score >= 80 ? (incomplete ? "warn" : "good") : score >= 50 ? "warn" : "bad";
  // The ring arc must reflect the ACTUAL score (a 71 must not render a 54% arc).
  const arc = score === null ? 0 : Math.max(0, Math.min(100, score));
  const ringColor =
    tone === "good" ? "var(--green)" : tone === "warn" ? "var(--yellow)" : tone === "bad" ? "var(--red)" : "var(--muted)";
  const findings = analysis?.findings ?? [];
  const visibleFindings = showAll ? findings : findings.slice(0, 5);
  const urgent = findings.filter((finding: any) => finding.severity >= 5 && !finding.tweakIds?.length);
  const critical = findings.filter((finding: any) => finding.severity >= 5).length;
  const high = findings.filter((finding: any) => finding.severity === 4).length;
  const actionable = findings.filter((finding: any) => finding.tweakIds?.length > 0).length;
  const severityKnown = analysis && (!incomplete || high + critical > 0);
  const severityLabels = ["", t("dashSevInfo"), t("dashSevLow"), t("dashSevMedium"), t("dashSevHigh"), t("dashSevCritical")];

  return <>
    <section className="dashboard-hero">
      <div className="hero-copy">
        <div className="eyebrow">{t("dashEyebrow")}</div>
        <h1>{t("dashTitle")}</h1>
        {urgent.map((finding: any, index: number) => {
          const { title, recommendation } = localizeFinding(finding, t);
          const drive = ["disk_health_warning", "drive_read_errors", "sys_drive_full"].includes(finding.code);
          const name = finding.params?.name ?? finding.params?.drive;
          return <div key={index} role="alert" className="critical-finding">
            <b>{t("dashSevCritical")} · {title}{name && ` · ${name}`}</b>
            <div>{drive ? t("backupFirst") : recommendation}</div>
          </div>;
        })}
        {incomplete && <p role="status">{t("dashIncomplete")}</p>}
        {!urgent.length && (!incomplete || findings.length > 0) && <p>{analysis ? localizeSummary(findings, t) : busy ? t("dashRunningFullAnalysis") : t("dashSub")}</p>}
        <div className="hero-actions">
          <button className={urgent.length ? "btn ghost" : "btn"} onClick={() => go("autoopt")}><span aria-hidden="true">⚡</span> {t("navAutoOpt")}</button>
          <button className="btn ghost" onClick={() => run(true)} disabled={busy}>{busy ? <><Spinner /> {t("dashAnalyzing")}</> : <>↻ {t("dashReanalyze")}</>}</button>
          {actionable > 0 && <button className="btn ghost" onClick={() => go("optimize")}>{actionable} · {t("dashFixInOptimize")} →</button>}
        </div>
        {meta && <div className="analysis-meta"><span className="status-dot is-ready" />{meta.fromCache ? `${t("dashCached")} · ` : ""}{t("dashAnalyzed")} {fmtAge(meta.time, lang)}</div>}
        <div className="muted" style={{ fontSize: 11.5, marginTop: 6 }}>{t("dashHealthScore")}: {t("dashScoreDef")}</div>
        <ErrorBanner msg={err} onRetry={() => run(true)} />
      </div>
      <div className="score-orbit" title={t("dashScoreDef")} style={{ background: `conic-gradient(${ringColor} 0 ${arc}%, rgba(255,255,255,.09) ${arc}%)` }}>
        <div className="score-inner">
          {score === null
            ? busy ? <Spinner /> : <span className="score-label">{t("repIncomplete")}</span>
            : <span className="score-value">{score}</span>}
          <span className="score-label">{t("dashHealthScore")}</span>
          {score !== null && <span className="score-total">/ 100</span>}
        </div>
      </div>
    </section>

    <section className="dashboard-stats">
      <div className="overview-stat"><span className="overview-icon blue">⌁</span><div><b>{analysis ? findings.length : "—"}</b><span>{t("dashFindings")}</span></div></div>
      <div className="overview-stat"><span className={`overview-icon ${!severityKnown ? "" : high + critical ? "red" : "green"}`}>{!severityKnown ? "·" : high + critical ? "!" : "✓"}</span><div><b>{severityKnown ? high + critical : "—"}</b><span>{t("dashSevHigh")}/{t("dashSevCritical")}</span></div></div>
      <button className="overview-stat action" onClick={() => go("optimize")}><span className="overview-icon violet">↗</span><div><b>{analysis ? actionable : "—"}</b><span>{t("dashFixInOptimize")}</span></div><span className="stat-arrow">→</span></button>
    </section>

    <HwWarnings page="dashboard" />

    <div className="dashboard-grid">
      <Card title={t("dashFindings")} style={{ minHeight: 260 }}>
        {!analysis && busy && <div className="loading-panel"><Spinner /></div>}
        {analysis && findings.length === 0 && (incomplete
          ? <div className="empty-state"><b>{t("repIncomplete")}</b></div>
          : <div className="empty-state"><span>✓</span><b>{t("dashNoIssues")}</b><p>{t("dashSub")}</p></div>)}
        <div className="finding-list">
          {visibleFindings.map((finding: any, index: number) => {
            const localized = localizeFinding(finding, t);
            return <div key={index} className="finding-row">
              <Badge cls={`sev-${finding.severity}`}>{severityLabels[finding.severity]}</Badge>
              <div className="finding-copy"><b>{localized.title}</b><span>{localized.recommendation}</span></div>
              {finding.tweakIds?.length > 0
                ? <button className="row-action" onClick={() => go("optimize", finding.tweakIds[0])}>{t("dashFix")}</button>
                : FINDING_PAGE[finding.code] && <button className="row-action" onClick={() => go(FINDING_PAGE[finding.code])}>{t("dashFix")}</button>}
            </div>;
          })}
        </div>
        {findings.length > 5 && (
          <button className="text-action" onClick={() => setShowAll(v => !v)}>
            {showAll ? `▲ ${t("dashShowFewer")}` : `▼ ${t("dashShowAll")} (${findings.length})`}
          </button>
        )}
      </Card>
      <Card title={t("dashHardwareProfile")}><HwProfileCard /></Card>
    </div>

    {mode === "expert" && analysis && <div className="expert-panel"><RawJson data={analysis} /></div>}
  </>;
}
