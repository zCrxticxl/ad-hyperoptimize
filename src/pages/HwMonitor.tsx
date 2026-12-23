import React, { useEffect, useRef, useState } from "react";
import { api } from "../api";
import { Card, Spinner, ErrorBanner } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";

// ─── helpers ─────────────────────────────────────────────────────────────────

function TempGauge({ tempC, label }: { tempC: number | null; label: string }) {
  if (tempC == null) return <span className="muted">-</span>;
  const color =
    tempC < 50 ? "var(--green)" :
    tempC < 70 ? "var(--accent)" :
    tempC < 85 ? "var(--orange)" : "var(--red)";
  const pct = Math.min(Math.round((tempC / 100) * 100), 100);
  return (
    <div style={{ marginBottom: 10 }}>
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 3 }}>
        <span style={{ fontSize: 13 }}>{label}</span>
        <span style={{ color, fontWeight: 700 }}>{tempC}°C</span>
      </div>
      <div style={{ background: "var(--bg2)", borderRadius: 4, height: 6 }}>
        <div style={{ width: `${pct}%`, height: "100%", background: color, borderRadius: 4, transition: "width 0.4s" }} />
      </div>
    </div>
  );
}

function WearBar({ pct }: { pct: number | null }) {
  const { t } = useLang();
  if (pct == null) return <span className="muted">-</span>;
  const color = pct < 50 ? "var(--green)" : pct < 80 ? "var(--orange)" : "var(--red)";
  return (
    <div>
      <div style={{ background: "var(--bg2)", borderRadius: 4, height: 5, marginTop: 3 }}>
        <div style={{ width: `${pct}%`, height: "100%", background: color, borderRadius: 4 }} />
      </div>
      <span style={{ fontSize: 11, color }}>{pct}% {t("hwmonWorn")}</span>
    </div>
  );
}

// ─── CPU Temps ────────────────────────────────────────────────────────────────

function CpuTempsCard({ data }: { data: any }) {
  const { t } = useLang();
  const zones: any[] = data?.cpuZones ?? [];

  return (
    <Card title={t("hwmonCpuThermalZones")}>
      {zones.length === 0 ? (
        <div>
          <div className="muted" style={{ marginBottom: 8 }}>
            {data?.cpuError
              ? `${t("hwmonNoAcpiData")} ${data.cpuError}`
              : t("hwmonNoAcpiZones")}
          </div>
          <div className="muted" style={{ fontSize: 12 }}>
            {t("hwmonInstallHint1")}{" "}
            <span style={{ color: "var(--accent)" }}>HWiNFO64</span> {t("hwmonOr")}{" "}
            <span style={{ color: "var(--accent)" }}>LibreHardwareMonitor</span> {t("hwmonFree")}.
            {t("hwmonWmiHint")}
          </div>
        </div>
      ) : (
        zones.map((z: any, i: number) => (
          <TempGauge key={i} tempC={z.tempC} label={z.name || `${t("hwmonZone")} ${i}`} />
        ))
      )}
    </Card>
  );
}

// ─── GPU ──────────────────────────────────────────────────────────────────────

function GpuCard({ data }: { data: any }) {
  const { t } = useLang();
  const gpus: any[] = data?.gpus ?? [];

  if (gpus.length === 0) {
    return (
      <Card title="GPU">
        <div className="muted" style={{ marginBottom: 8 }}>
          {t("hwmonNoGpuData")}
        </div>
        <div className="muted" style={{ fontSize: 12 }}>
          {t("hwmonNvidiaHint")}<br />
          {t("hwmonAmdHint")}
        </div>
      </Card>
    );
  }

  return (
    <>
      {gpus.map((g: any, i: number) => (
        <Card key={i} title={`GPU · ${g.name ?? t("hwmonUnknown")}`}>
          <TempGauge tempC={g.tempC} label={t("hwmonTempLabel")} />
          {g.utilPct != null && (
            <div style={{ marginBottom: 10 }}>
              <div className="row" style={{ justifyContent: "space-between", marginBottom: 3 }}>
                <span style={{ fontSize: 13 }}>{t("hwmonGpuUtilisation")}</span>
                <span style={{ fontWeight: 700 }}>{g.utilPct}%</span>
              </div>
              <div style={{ background: "var(--bg2)", borderRadius: 4, height: 6 }}>
                <div style={{ width: `${g.utilPct}%`, height: "100%", background: "var(--accent)", borderRadius: 4 }} />
              </div>
            </div>
          )}
          <table className="tbl"><tbody>
            {g.memUsedMb != null && (
              <tr>
                <td className="muted">{t("hwmonVram")}</td>
                <td>{g.memUsedMb} / {g.memTotalMb} MB{g.memTotalMb > 0 && ` (${Math.round(g.memUsedMb / g.memTotalMb * 100)}%)`}</td>
              </tr>
            )}
            {g.powerW != null && <tr><td className="muted">{t("hwmonPowerDraw")}</td><td>{g.powerW} W</td></tr>}
            {g.powerW == null && g.powerPct != null && <tr><td className="muted">{t("hwmonPowerDraw")}</td><td>{g.powerPct} %</td></tr>}
            {g.fanRpm != null && <tr><td className="muted">{t("hwMonFanSpeeds")}</td><td>{g.fanRpm} RPM</td></tr>}
            {g.clockMhz != null && <tr><td className="muted">{t("hwmonCoreClock")}</td><td>{g.clockMhz} MHz</td></tr>}
            {g.vendor && <tr><td className="muted">{t("hwmonVendor")}</td><td>{g.vendor}</td></tr>}
          </tbody></table>
        </Card>
      ))}
    </>
  );
}

// ─── SSD S.M.A.R.T. ──────────────────────────────────────────────────────────

const HEALTH_COLOR: Record<string, string> = {
  good:    "var(--green)",
  Healthy: "var(--green)",
  warning: "var(--orange)",
  Warning: "var(--orange)",
  bad:     "var(--red)",
  Unhealthy: "var(--red)",
};

/** Backend health value -> Windows' own word, which engineText translates. */
const HEALTH_NAME: Record<string, string> = { good: "Healthy", warning: "Warning", bad: "Unhealthy" };

function SmartCard({ data, onRetry }: { data: any; onRetry: () => void }) {
  const { t, lang } = useLang();
  const disks: any[] = data?.disks ?? [];

  return (
    <Card title={`${t("hwmonDiskHealth")} (${disks.length} ${t("hwmonDrives")})`}>
      {data?.error
        ? <ErrorBanner msg={`${t("readFailed")} ${data.error}`} onRetry={onRetry} />
        : disks.length === 0 && <div className="muted">{t("hwmonNoDiskData")}</div>}
      {disks.map((d: any, i: number) => (
        <div key={i} style={{ marginBottom: i < disks.length - 1 ? 16 : 0, paddingBottom: i < disks.length - 1 ? 16 : 0, borderBottom: i < disks.length - 1 ? "1px solid var(--border)" : "none" }}>
          {d.error ? (
            <div className="muted">{d.error}</div>
          ) : (
            <>
              <div className="row" style={{ marginBottom: 8, alignItems: "center", gap: 10 }}>
                <b>{d.name}</b>
                <span className="muted" style={{ fontSize: 11 }}>{d.type} · {d.bus} · {d.sizeGb} GB</span>
                <span style={{ marginLeft: "auto", color: HEALTH_COLOR[d.health] ?? "var(--fg)", fontWeight: 700 }}>
                  ● {engineText(HEALTH_NAME[d.health] ?? d.health, lang) || t("hwmonUnknown")}
                </span>
              </div>
              <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "4px 20px" }}>
                <div>
                  <div className="muted" style={{ fontSize: 11 }}>{t("hwmonTempLabel")}</div>
                  {d.tempC != null
                    ? <TempGauge tempC={d.tempC} label="" />
                    : <span className="muted">-</span>}
                </div>
                <div>
                  <div className="muted" style={{ fontSize: 11 }}>{t("hwmonWearLevel")}</div>
                  <WearBar pct={d.wearPct} />
                </div>
                <div>
                  <div className="muted" style={{ fontSize: 11 }}>{t("hwmonPowerOnHours")}</div>
                  <span>{d.powerOnHours != null ? `${d.powerOnHours} h` : "-"}</span>
                </div>
                <div>
                  <div className="muted" style={{ fontSize: 11 }}>{t("hwmonReadErrors")}</div>
                  <span style={{ color: d.uncorrected > 0 ? "var(--red)" : "var(--fg)" }}>
                    {d.readErrors != null ? d.readErrors : "-"}
                    {d.uncorrected > 0 && <span style={{ color: "var(--red)" }}> ({d.uncorrected} {t("hwmonUncorrected")})</span>}
                  </span>
                </div>
              </div>
            </>
          )}
        </div>
      ))}
    </Card>
  );
}

// ─── Page ─────────────────────────────────────────────────────────────────────

export default function HwMonitor() {
  const { t } = useLang();
  const interp = (tpl: string, params: Record<string, string>) => {
    let s = tpl;
    for (const [k, v] of Object.entries(params)) s = s.replaceAll(`{${k}}`, v);
    return s;
  };
  const [data, setData] = useState<any>(null);
  const [busy, setBusy] = useState(false);
  const [ts, setTs] = useState<string>("");
  const [err, setErr] = useState("");
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);
  const mounted = useRef(false);
  const errStreak = useRef(0);
  // A slow hwFull() must not stack up: skip poll ticks while one is in flight.
  const inFlight = useRef(false);

  // Auto-refresh stops after 3 consecutive failures so a broken backend is not
  // polled (and the error not re-flashed) every 10s; a successful load — e.g.
  // via the manual "refresh now" link — resumes it.
  const startPolling = () => {
    if (mounted.current && timer.current === null) timer.current = setInterval(load, 10_000);
  };
  const stopPolling = () => {
    if (timer.current !== null) { clearInterval(timer.current); timer.current = null; }
  };

  const load = async () => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    try {
      const d = await api.hwFull();
      if (!mounted.current) return;
      setData(d);
      setTs(new Date().toLocaleTimeString());
      setErr("");
      errStreak.current = 0;
      startPolling();
    } catch (e: any) {
      setErr(String(e));
      errStreak.current += 1;
      if (errStreak.current >= 3) stopPolling();
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
  };

  useEffect(() => {
    mounted.current = true;
    load();
    startPolling();
    return () => { mounted.current = false; stopPolling(); };
  }, []);

  return (
    <>
      <h1 className="page-title">🌡 {t("hwMonTitle")}</h1>
      <div className="page-sub">
        {t("hwMonSub")}
        {ts && <> · {interp(t("hwMonUpdated"), { ts })}</>}
        {" · "}
        <a style={{ color: "var(--accent)", cursor: "pointer" }} onClick={load}>
          {busy ? t("hwMonRefreshing") : t("hwMonRefreshNow")}
        </a>
        {" " + t("hwMonAutoRefresh")}
      </div>

      {!data && err ? (
        <ErrorBanner msg={err} onRetry={load} />
      ) : !data ? (
        <div style={{ display: "flex", alignItems: "center", gap: 12, marginTop: 40 }}>
          <Spinner /> <span className="muted">{t("hwMonLoading")}</span>
        </div>
      ) : (
        <>
          {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14, marginBottom: 14 }}>
            <CpuTempsCard data={data.temps} />
            <GpuCard data={data.temps} />
          </div>
          <SmartCard data={data.smart} onRetry={load} />

          {(data.fans?.fans ?? []).length > 0 && (
            <Card title={t("hwMonFanSpeeds")} style={{ marginTop: 14 }}>
              {data.fans.fans.map((f: any, i: number) => (
                <div key={i} className="row" style={{ padding: "4px 0", borderBottom: "1px solid var(--border)" }}>
                  <span style={{ flex: 1 }}>{f.name}</span>
                  <span>{f.rpm > 0 ? `${f.rpm} RPM` : f.desiredRpm > 0 ? `${t("fanTargetSpeed")}: ${f.desiredRpm} RPM` : "-"}</span>
                </div>
              ))}
            </Card>
          )}

          <div className="muted" style={{ fontSize: 11, marginTop: 14 }}>
            {t("hwmonSourceNote")}
          </div>
        </>
      )}
    </>
  );
}
