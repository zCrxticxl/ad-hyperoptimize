import React, { useEffect, useRef, useState } from "react";
import { api, onMetrics, Metrics } from "../api";
import { Card, Bar, Spinner } from "../components/ui";
import { useLang } from "../i18n";
import {
  LineChart, Line, XAxis, YAxis, Tooltip, ResponsiveContainer, CartesianGrid,
} from "recharts";

const MAX_POINTS = 60;

export default function Monitor() {
  const { t } = useLang();
  const [latest, setLatest] = useState<Metrics | null>(null);
  const [series, setSeries] = useState<any[]>([]);
  const [err, setErr] = useState("");
  const unlisten = useRef<(() => void) | null>(null);

  useEffect(() => {
    let active = true;
    // Subscribe to metrics FIRST, then start the monitor, otherwise the first
    // emission (which can lag a few seconds while sysinfo initializes on first
    // start) is missed and the page appears empty on the first open.
    onMetrics((m) => {
      if (!active) return;
      setLatest(m);
      setSeries((s) => {
        const next = [...s, {
          t: m.t,
          cpu: m.cpuTotal,
          mem: m.memTotalMb > 0 ? (m.memUsedMb / m.memTotalMb) * 100 : 0,
          rx: m.netRxKbs,
          tx: m.netTxKbs,
        }];
        return next.length > MAX_POINTS ? next.slice(-MAX_POINTS) : next;
      });
    }).then((u) => {
      if (!active) { u(); return; }
      unlisten.current = u;
      api.startMonitor().catch((e: any) => setErr(String(e)));
    });
    return () => {
      active = false;
      unlisten.current?.();
      api.stopMonitor();
    };
  }, []);

  // Scale each direction by its visible peak, including the latest sample.
  function rate(key: "rx" | "tx") {
    const peak = Math.max(0, ...series.map(point => point[key]));
    const divisor = peak >= 1024 ** 2 ? 1024 ** 2 : peak >= 1024 ? 1024 : 1;
    const unit = divisor === 1 ? "KB/s" : divisor === 1024 ? "MB/s" : "GB/s";
    const value = latest && (key === "rx" ? latest.netRxKbs : latest.netTxKbs);
    return { divisor, unit, text: value == null ? "—" : (value / divisor).toFixed(divisor === 1 ? 0 : 1) + " " + unit };
  }
  const down = rate("rx"), up = rate("tx");
  const points = series.map(point => ({ ...point, rx: point.rx / down.divisor, tx: point.tx / up.divisor }));

  const chart = (key: string, color: string, unit: string, domain?: [number, number]) => (
    <ResponsiveContainer width="100%" height={170}>
      <LineChart data={points}>
        <CartesianGrid stroke="#232b3d" strokeDasharray="3 3" />
        <XAxis dataKey="t" tick={{ fill: "#8b95a8", fontSize: 12 }} interval="preserveStartEnd" />
        <YAxis tick={{ fill: "#8b95a8", fontSize: 12 }} domain={domain ?? [0, "auto"]} width={54} />
        <Tooltip
          contentStyle={{ background: "#161b27", border: "1px solid #232b3d", borderRadius: 8 }}
          formatter={(v: any) => [`${Number(v).toFixed(1)} ${unit}`, key]}
        />
        <Line type="monotone" dataKey={key} stroke={color} dot={false} strokeWidth={2} isAnimationActive={false} />
      </LineChart>
    </ResponsiveContainer>
  );

  return (
    <>
      <h1 className="page-title">{t("monTitle")}</h1>
      <div className="page-sub">{t("monSub")} {series.length > 0 && <span>{t("monitorPeriod")} · {series[0].t} – {series[series.length - 1].t}</span>}</div>
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}
      {!latest && !err && (
        <div className="row" style={{ gap: 10, marginBottom: 12 }}>
          <Spinner /> <span className="muted">{t("monConnecting")}</span>
        </div>
      )}

      <div className="grid grid-4">
        <Card title={t("monCpu")}><div className="stat-big">{latest?.cpuTotal.toFixed(1) ?? "-"}%</div>
          <div className="stat-sub">{latest?.freqMhz ? `${latest.freqMhz} MHz` : ""}</div></Card>
        <Card title={t("monMemory")}><div className="stat-big">{latest && latest.memTotalMb > 0 ? ((latest.memUsedMb / latest.memTotalMb) * 100).toFixed(0) : "-"}%</div>
          <div className="stat-sub">{latest ? `${(latest.memUsedMb / 1024).toFixed(1)} / ${(latest.memTotalMb / 1024).toFixed(1)} GB` : ""}</div></Card>
        <Card title={t("monNetDown")}><div className="stat-big">{down.text}</div></Card>
        <Card title={t("monNetUp")}><div className="stat-big">{up.text}</div></Card>
      </div>

      <div className="grid grid-2 mt">
        <Card title={t("monCpuUsagePct")}>{chart("cpu", "#4f8cff", "%", [0, 100])}</Card>
        <Card title={t("monMemUsagePct")}>{chart("mem", "#7c5cff", "%", [0, 100])}</Card>
      </div>
      <div className="grid grid-2 mt">
        <Card title={t("monNetDown") + " " + down.unit}>{chart("rx", "#3fd68f", down.unit)}</Card>
        <Card title={t("monNetUp") + " " + up.unit}>{chart("tx", "#ffd166", up.unit)}</Card>
      </div>

      <div className="grid grid-2 mt">
        <Card title={t("monTopProcsCpu")}>
          <table className="tbl">
            <tbody>
              {latest?.topCpu.map((p, i) => (
                <tr key={i}><td>{p.name}</td><td style={{ width: 70 }}>{p.cpu}%</td><td className="muted" style={{ width: 90 }}>{p.memMb} MB</td></tr>
              ))}
            </tbody>
          </table>
        </Card>
        <Card title={t("monTopProcsMem")}>
          <table className="tbl">
            <tbody>
              {latest?.topMem.map((p, i) => (
                <tr key={i}><td>{p.name}</td><td style={{ width: 90 }}>{p.memMb} MB</td><td className="muted" style={{ width: 70 }}>{p.cpu}%</td></tr>
              ))}
            </tbody>
          </table>
        </Card>
      </div>

      <Card title={t("monDisks")} style={{ marginTop: 14 }}>
        {latest?.disks.map((d, i) => {
          const used = d.totalGb > 0 ? ((d.totalGb - d.freeGb) / d.totalGb) * 100 : 0;
          return (
            <div key={i} className="mt">
              <div className="row" style={{ justifyContent: "space-between" }}>
                <span>{d.name}</span>
                <span className="muted">{d.freeGb.toFixed(1)} GB {t("monFreeOf")} {d.totalGb.toFixed(0)} GB</span>
              </div>
              <Bar pct={used} color={used > 90 ? "var(--red)" : undefined} />
            </div>
          );
        })}
      </Card>
    </>
  );
}
