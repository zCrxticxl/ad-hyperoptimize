import React, { useRef, useState } from "react";
import { api } from "../api";
import { Card, Spinner, Badge } from "../components/ui";
import { useLang } from "../i18n";

type CheckResult = {
  kind: string; label: string; output: string;
  result: "clean" | "repaired" | "corrupt" | "error" | "unknown";
  restored?: boolean;
};

// CheckHealth only reports what was known before the repair. A clean ScanHealth
// after a successful RestoreHealth settles that finding.
function addResult(prev: Record<string, CheckResult>, id: string, r: CheckResult) {
  const next = { ...prev, [id]: r };
  const check = prev.dism_check;
  if (check?.result === "corrupt") {
    if (id === "dism_restore" && r.result === "repaired") next.dism_check = { ...check, restored: true };
    if (id === "dism_scan" && r.result === "clean" && check.restored) next.dism_check = { ...check, result: "repaired" };
  }
  return next;
}

const RESULT_META: Record<string, { cls: string; icon: string; labelKey: string }> = {
  clean:    { cls: "st-applied",  icon: "✔", labelKey: "clean" },
  repaired: { cls: "risk-Medium", icon: "⚡", labelKey: "repaired" },
  corrupt:  { cls: "risk-High",   icon: "✘", labelKey: "corrupt" },
  error:    { cls: "risk-High",   icon: "✘", labelKey: "error" },
  unknown:  { cls: "st-unknown",  icon: "?", labelKey: "unknown" },
};

type CheckDef = {
  id: string; labelKey: string; icon: string;
  descKey: string; timeKey: string;
};

const CHECKS: CheckDef[] = [
  { id: "dism_check",     icon: "🩺", labelKey: "dismCheckLabel",      descKey: "dismCheckDesc",      timeKey: "dismCheckTime" },
  { id: "dism_restore",   icon: "♻", labelKey: "dismRestoreLabel",    descKey: "dismRestoreDesc",    timeKey: "dismRestoreTime" },
  { id: "sfc",            icon: "🔧", labelKey: "sfcLabel",            descKey: "sfcDesc",            timeKey: "sfcTime" },
  { id: "dism_scan",      icon: "🔍", labelKey: "dismScanLabel",       descKey: "dismScanDesc",       timeKey: "dismScanTime" },
  { id: "dism_component", icon: "🧹", labelKey: "dismComponentLabel",  descKey: "dismComponentDesc",  timeKey: "dismComponentTime" },
];

// Use the same command names on the cards and in the recommended workflow.
const CHECK_LABELS: Record<string, string> = {
  sfc:            "SFC /scannow",
  dism_check:     "DISM CheckHealth",
  dism_scan:      "DISM ScanHealth",
  dism_restore:   "DISM RestoreHealth",
  dism_component: "DISM ComponentCleanup",
};

export default function HealthCheck({ admin }: { admin: boolean }) {
  const { t } = useLang();
  const [results, setResults] = useState<Record<string, CheckResult>>({});
  const [running, setRunning] = useState<string | null>(null);
  const [err, setErr]         = useState("");
  const logRef                = useRef<HTMLDivElement>(null);
  const [log, setLog]         = useState<string[]>([]);

  const push = (m: string) => {
    setLog(l => {
      const next = [...l, `[${new Date().toLocaleTimeString()}] ${m}`];
      setTimeout(() => logRef.current?.scrollTo({ top: 99999, behavior: "smooth" }), 50);
      return next;
    });
  };

  const run = async (id: string) => {
    if (!admin) { setErr(t("adminRequired")); return; }
    setRunning(id); setErr("");
    setResults(prev => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    const label = CHECK_LABELS[id];
    push(`▶ ${label}…`);
    try {
      const r = await api.healthRun(id) as CheckResult;
      setResults(prev => addResult(prev, id, r));
      const meta = RESULT_META[r.result] ?? RESULT_META.unknown;
      if (r.output) {
        const lines = r.output.split("\n");
        const excerpt = id === "sfc" ? lines.slice(-20) : lines.slice(0, 20);
        excerpt.forEach(push);
      }
      const verdict = id === "sfc" && r.result === "unknown"
        ? t("sfcInconclusive") : t(meta.labelKey as any);
      push(`${meta.icon} ${label}: ${verdict}`);
    } catch (e: any) {
      setResults(prev => addResult(prev, id, { kind: id, label, output: "", result: "unknown" }));
      setErr(String(e));
      push(`✘ ${label}: ${e}`);
    } finally { setRunning(null); }
  };

  const allDone    = Object.values(results).length;
  const hasProblem = Object.values(results).some(r => r.result === "corrupt" || r.result === "error");
  const hasRepaired = Object.values(results).some(r => r.result === "repaired");
  const hasUnknown = Object.values(results).some(r => r.result === "unknown");
  const repairedCount = Object.values(results).filter(r => r.result === "repaired").length;
  const unknownCount   = Object.values(results).filter(r => r.result === "unknown").length;

  // Only summarise once EVERY check has run, a green "all good" while other
  // checks are still pending would be a false success.
  const summary = allDone === CHECKS.length && allDone > 0
    ? hasProblem
      ? { tone: "bad", text: t("healthCorrupt") }
      : hasRepaired
      ? { tone: "warn", text: `⚡ ${repairedCount} ${t("repaired")}` }
      : hasUnknown
      ? { tone: "warn", text: `? ${unknownCount} ${t("unknown")}` }
      : { tone: "good", text: `✔ ${allDone} ${t("healthAllGood")}` }
    : null;

  const TONE: Record<string, { bg: string; border: string }> = {
    good: { bg: "rgba(34,197,94,.1)",  border: "var(--green)" },
    warn: { bg: "rgba(245,158,11,.1)", border: "var(--orange)" },
    bad:  { bg: "rgba(239,68,68,.1)",  border: "var(--red)" },
  };

  return (
    <>
      <h1 className="page-title">{t("healthTitle")}</h1>
      <div className="page-sub">{t("healthSub")}</div>

      {!admin && <div className="warn-banner">{t("healthAdminWarn")}</div>}
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}

      {summary && (
        <div className="status-banner" style={{ background: TONE[summary.tone].bg, borderColor: TONE[summary.tone].border, marginBottom: 16 }}>
          {summary.text}
        </div>
      )}

      <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
        {CHECKS.map((chk, index) => {
          const cleanup = chk.id === "dism_component";
          const repair = chk.id === "dism_restore" || chk.id === "sfc";
          const res    = results[chk.id];
          const isRun  = running === chk.id;
          const meta   = res ? (RESULT_META[res.result] ?? RESULT_META.unknown) : null;
          const label  = CHECK_LABELS[chk.id];
          const desc   = t(chk.descKey as any);
          const time   = t(chk.timeKey as any);
          return (
            <Card key={chk.id} title="">
              <div style={{ display: "flex", alignItems: "flex-start", gap: 14 }}>
                <div style={{ fontSize: 28, lineHeight: 1, minWidth: 32 }}>{chk.icon}</div>
                <div style={{ flex: 1 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
                    <span style={{ fontWeight: 700 }}><b>{index + 1}.</b> {label}</span>
                    <Badge cls={cleanup ? "st-unknown" : repair ? "risk-Medium" : "st-applied"}>
                      {t(cleanup ? "optionalCleanup" : repair ? "repairAction" : "hcCntReview")}
                    </Badge>
                    <span className="muted" style={{ fontSize: 11 }}>{time}</span>
                    {meta && <Badge cls={meta.cls}>{meta.icon} {t(meta.labelKey as any)}</Badge>}
                  </div>
                  <div className="muted" style={{ fontSize: 12, marginTop: 3 }}>{desc}</div>
                  {res && res.output && (
                    <details style={{ marginTop: 8 }}>
                      <summary className="muted" style={{ cursor: "pointer", fontSize: 11 }}>
                        {t("output")} ({res.output.split("\n").length} {t("lines")})
                      </summary>
                      <pre style={{
                        fontSize: 10, lineHeight: 1.6,
                        background: "var(--bg2)", borderRadius: 4,
                        padding: "6px 8px", margin: "6px 0 0",
                        maxHeight: 200, overflowY: "auto",
                        whiteSpace: "pre-wrap", wordBreak: "break-all",
                        color: "var(--muted)",
                      }}>
                        {res.output}
                      </pre>
                    </details>
                  )}
                </div>
                <button
                  className={index === 0 ? "btn" : "btn ghost"}
                  disabled={!!running || !admin}
                  onClick={() => run(chk.id)}
                  style={{ minWidth: 100, flexShrink: 0 }}
                >
                  {isRun ? <><Spinner /> {t("running")}</> : t("run")}
                </button>
              </div>
            </Card>
          );
        })}
      </div>

      <div style={{ marginTop: 16 }}>
        <Card title={t("healthWorkflow")}>
          <ol className="muted" style={{ margin: 0, paddingLeft: 20, fontSize: 13, lineHeight: 2 }}>
            <li><strong>{CHECK_LABELS.dism_check}</strong>: {t("hw1")}</li>
            <li><strong>{CHECK_LABELS.dism_restore}</strong>: {t("hw2")}</li>
            <li><strong>{CHECK_LABELS.sfc}</strong>: {t("hw3")}</li>
            <li><strong>{CHECK_LABELS.dism_scan}</strong>: {t("hw4")}</li>
            <li><strong>{CHECK_LABELS.dism_component}</strong>: {t("hw5")}</li>
          </ol>
        </Card>
      </div>

      {log.length > 0 && (
        <div style={{ marginTop: 16 }}>
          <Card title={t("liveLog")}>
            <div
              ref={logRef}
              className="mono"
              style={{
                fontSize: 11, lineHeight: 1.8,
                maxHeight: 220, overflowY: "auto",
                background: "var(--bg2)", borderRadius: 4,
                padding: "6px 8px",
              }}
            >
              {log.map((l, i) => {
                const col = l.includes("✔") ? "var(--green)"
                  : l.includes("✘") ? "var(--red)"
                  : l.includes("▶") ? "var(--accent)"
                  : "var(--muted)";
                return <div key={i} style={{ color: col }}>{l}</div>;
              })}
            </div>
          </Card>
        </div>
      )}
    </>
  );
}
