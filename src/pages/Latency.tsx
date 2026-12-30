import React, { useEffect, useState } from "react";
import { api } from "../api";
import { Card, ActionBtn, Bar } from "../components/ui";
import { HwWarnings } from "../components/HwWarnings";
import { useLang } from "../i18n";
import { DriverLatencyTable } from "../components/diag/DriverLatencyTable";

const RATING_COLOR: Record<string, string> = {
  excellent: "var(--green)",
  good: "var(--cyan)",
  fair: "var(--yellow)",
  poor: "var(--red)",
};

export default function Latency() {
  const { t } = useLang();
  const [probe, setProbe] = useState<any | null>(null);
  const [counters, setCounters] = useState<any[] | null>(null);
  const [trace, setTrace] = useState<string>("");
  const [traceResult, setTraceResult] = useState<any | null>(null);
  const [recording, setRecording] = useState<boolean | null>(null);

  useEffect(() => {
    let active = true;
    api.wprStatus().then(value => {
      if (active) setRecording(value);
    }).catch(error => {
      if (active) { setTrace(String(error)); setRecording(false); }
    });
    return () => { active = false; };
  }, []);

  const traceFailure = async (error: unknown) => {
    setTrace(String(error));
    try { setRecording(await api.wprStatus()); }
    catch (statusError) { setTrace(`${error} (${statusError})`); }
  };

  return (
    <>
      <h1 className="page-title">{t("latTitle")}</h1>
      <div className="page-sub">
        {t("latSub")}
      </div>
      <HwWarnings page="latency" />

      <Card title={t("latStep1Title")}>
        <div className="muted" style={{ marginBottom: 10 }}>
          {t("latStep1Desc")}
        </div>
        <ActionBtn label={t("latRunProbe")} onRun={async () => setProbe(await api.stallProbe(5))} />
        {probe && !probe.error && (
          <div className="mt">
            <span className="stat-big" style={{ color: RATING_COLOR[probe.rating] }}>
              {String(probe.rating ?? t("unknown")).toUpperCase()}
            </span>
            <table className="tbl mt">
              <tbody>
                <tr><td className="muted">{t("latMedianStall")}</td><td>{probe.p50us} µs</td></tr>
                <tr><td className="muted">{t("lat99thPercentile")}</td><td>{probe.p99us} µs</td></tr>
                <tr><td className="muted">{t("lat999thPercentile")}</td><td>{probe.p999us} µs</td></tr>
                <tr><td className="muted">{t("latWorstStall")}</td><td style={{ color: RATING_COLOR[probe.rating], fontWeight: 700 }}>{probe.maxUs} µs</td></tr>
                <tr><td className="muted">{t("latStallsOver")}</td><td>{probe.stallsOver250us} / {probe.stallsOver1ms}</td></tr>
              </tbody>
            </table>
            <div className="tweak-detail mt">{probe.explanation}</div>
          </div>
        )}
        {probe?.error && <div className="mt" style={{ color: "var(--red)" }}>{probe.error}</div>}
      </Card>

      <Card title={t("latStep2Title")} style={{ marginTop: 14 }}>
        <div className="muted" style={{ marginBottom: 10 }}>
          {t("latStep2Desc")}
        </div>
        <ActionBtn label={t("latSampleCounters")} onRun={async () => {
          setCounters(null);
          const r = await api.latencyCounters(5);
          const rows = Array.isArray(r) ? r : [r];
          const error = rows.find(row => row?.error)?.error;
          if (error) throw new Error(String(error));
          if (!rows.length || !rows.every(row =>
            (typeof row?.core === "string" ? row.core.trim() : Number.isFinite(row?.core)) &&
            [row.avgDpcPct, row.maxDpcPct, row.avgIntPct, row.avgDpcRate].every(Number.isFinite)
          )) throw new Error(t("latCountersMissing"));
          setCounters(rows);
        }} />
        {counters && (
          <table className="tbl mt">
            <thead><tr><th scope="col">{t("latCore")}</th><th scope="col">{t("latAvgDpcPct")}</th><th scope="col">{t("latPeakDpcPct")}</th><th scope="col">{t("latAvgIntPct")}</th><th scope="col">{t("latDpcRate")}</th><th scope="col"></th></tr></thead>
            <tbody>
              {[...counters]
                .sort((a, b) => String(a.core).localeCompare(String(b.core), undefined, { numeric: true }))
                .map((c: any, i: number) => (
                  <tr key={i}>
                    <td>{c.core}</td>
                    <td style={{ color: c.avgDpcPct > 2 ? "var(--orange)" : undefined }}>{c.avgDpcPct}</td>
                    <td style={{ color: c.maxDpcPct > 10 ? "var(--red)" : undefined }}>{c.maxDpcPct}</td>
                    <td>{c.avgIntPct}</td>
                    <td>{c.avgDpcRate}</td>
                    <td style={{ width: 120 }}><Bar pct={Math.min(100, c.avgDpcPct * 10)} color={c.avgDpcPct > 2 ? "var(--orange)" : undefined} /></td>
                  </tr>
                ))}
            </tbody>
          </table>
        )}
      </Card>

      <Card title={t("latStep3Title")} style={{ marginTop: 14 }}>
        <div className="muted" style={{ marginBottom: 10 }}>
          {t("latStep3Desc")}
        </div>
        <div className="row">
          {recording === null ? null : !recording ? (
            <ActionBtn label={t("latStartRecording")} onRun={async () => {
              try { setTrace(await api.wprStart()); setRecording(true); setTraceResult(null); }
              catch (e) { await traceFailure(e); }
            }} />
          ) : (
            <>
              <ActionBtn label={t("latStopSave")} className="btn danger" onRun={async () => {
                try { setTraceResult(await api.wprStop()); setTrace(""); setRecording(false); }
                catch (e) { await traceFailure(e); }
              }} />
              <ActionBtn label={t("cancel")} className="btn ghost" onRun={async () => {
                try { setTrace(await api.wprCancel()); setRecording(false); }
                catch (e) { await traceFailure(e); }
              }} />
            </>
          )}
        </div>
        {trace && <div className="mt" style={{ color: recording ? "var(--yellow)" : "var(--muted)" }}>{trace}</div>}
        {traceResult && (
          <div className="mt">
            <div style={{ color: "var(--green)" }}>✔ {t("latTraceSaved")}</div>
            <DriverLatencyTable analysis={traceResult.analysis} />
            <div className="mono muted mt">{traceResult.etlPath}</div>
            <div className="tweak-detail mt">{traceResult.next}</div>
            <button className="btn ghost small mt" onClick={() => api.openPath(traceResult.etlPath.replace(/\\[^\\]+$/, ""))}>
              {t("latOpenTraceFolder")}
            </button>
          </div>
        )}
      </Card>
    </>
  );
}
