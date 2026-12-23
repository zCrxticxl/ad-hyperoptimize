import React, { useEffect, useState } from "react";
import { api, fmtBytes, fmtAge } from "../api";
import { Card, Spinner, RawJson, ActionBtn } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";
import type { Mode } from "../App";

const asArr = (v: any) => (Array.isArray(v) ? v : v && !v.error ? [v] : []);

export default function Hardware({ mode }: { mode: Mode }) {
  const { t, lang } = useLang();
  const [scan, setScan] = useState<any | null>(null);
  const [meta, setMeta] = useState<{ time: string; fromCache: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const [boot, setBoot] = useState<any | null>(null);
  const [net, setNet] = useState<any | null>(null);
  const [dns, setDns] = useState<any | null>(null);

  const load = (force: boolean) => {
    setBusy(true);
    api
      .fullScan(force)
      .then((env) => {
        setScan(env.data);
        setMeta({ time: env.time, fromCache: env.fromCache });
      })
      .catch((e) => setScan({ error: String(e) }))
      .finally(() => setBusy(false));
  };

  useEffect(() => {
    load(false); // cached → instant after first run
  }, []);

  if (!scan)
    return (
      <>
        <h1 className="page-title">{t("hwTitle")}</h1>
        <div className="page-sub">{t("hwSub")}</div>
        <Spinner /> <span className="muted">{t("hwScanningFirstRun")}</span>
      </>
    );

  const cpu = asArr(scan.cpu)[0] ?? {};
  const os = scan.os ?? {};

  return (
    <>
      <h1 className="page-title">{t("hwTitle")}</h1>
      <div className="page-sub">
        {meta && <>{t("hwScanned")} {fmtAge(meta.time, lang)}{meta.fromCache ? ` (${t("hwCached")})` : ""} · </>}
        <button className="text-action" onClick={() => load(true)}>
          {busy ? t("hwRescanning") : t("hwRescanNow")}
        </button>
      </div>

      {scan.error && (
        <div className="warn-banner" style={{ borderColor: "var(--red)", color: "var(--red)", background: "rgba(255,97,125,.08)" }}>
          <b>⚠ </b>{scan.error}, <button className="btn small ghost" onClick={() => load(true)}>↻ {t("hwRescanNow")}</button>
        </div>
      )}

      <div className="grid grid-2">
        <Card title={t("hwOperatingSystem")}>
          <table className="tbl">
            <tbody>
              <tr><td className="muted">{t("hwEdition")}</td><td>{os.Caption}</td></tr>
              <tr><td className="muted">{t("hwBuild")}</td><td>{os.Version} ({os.BuildNumber})</td></tr>
              <tr><td className="muted">{t("hwArchitecture")}</td><td>{os.OSArchitecture}</td></tr>
              <tr><td className="muted">{t("hwRam")}</td><td>{os.TotalVisibleMemorySize ? (os.TotalVisibleMemorySize / 1048576).toFixed(1) + ` GB ${t("hwTotal")}, ` + (os.FreePhysicalMemory / 1048576).toFixed(1) + ` GB ${t("hwFree")}` : "-"}</td></tr>
            </tbody>
          </table>
        </Card>
        <Card title={t("hwCpu")}>
          <table className="tbl">
            <tbody>
              <tr><td className="muted">{t("hwModel")}</td><td>{cpu.Name}</td></tr>
              <tr><td className="muted">{t("hwCoresThreads")}</td><td>{cpu.NumberOfCores} / {cpu.NumberOfLogicalProcessors}</td></tr>
              <tr><td className="muted">{t("hwClock")}</td><td>{cpu.CurrentClockSpeed} MHz ({t("hwMax")} {cpu.MaxClockSpeed})</td></tr>
              <tr><td className="muted">{t("hwL3Cache")}</td><td>{cpu.L3CacheSize ? (cpu.L3CacheSize / 1024).toFixed(0) + " MB" : "-"}</td></tr>
              <tr><td className="muted">{t("hwVirtualization")}</td><td>{String(cpu.VirtualizationFirmwareEnabled ?? "-")}</td></tr>
            </tbody>
          </table>
        </Card>
      </div>

      <div className="grid grid-2 mt">
        <Card title={t("hwGpu")}>
          {asArr(scan.gpu).map((g: any, i: number) => (
            <table className="tbl" key={i}>
              <tbody>
                <tr><td className="muted">{t("hwAdapter")}</td><td>{g.Name}</td></tr>
                <tr><td className="muted">{t("hwDriver")}</td><td>{g.DriverVersion}</td></tr>
                <tr><td className="muted">{t("hwMode")}</td><td>{g.VideoModeDescription} @ {g.CurrentRefreshRate} Hz</td></tr>
              </tbody>
            </table>
          ))}
        </Card>
        <Card title={t("hwMotherboardBios")}>
          <table className="tbl">
            <tbody>
              <tr><td className="muted">{t("hwBoard")}</td><td>{scan.board?.Manufacturer} {scan.board?.Product}</td></tr>
              <tr><td className="muted">{t("hwBios")}</td><td>{scan.bios?.Manufacturer} {scan.bios?.SMBIOSBIOSVersion}</td></tr>
            </tbody>
          </table>
        </Card>
      </div>

      <Card title={t("hwStorageSmart")} style={{ marginTop: 14 }}>
        <table className="tbl">
          <thead><tr><th scope="col">{t("hwDisk")}</th><th scope="col">{t("hwType")}</th><th scope="col">{t("hwBus")}</th><th scope="col">{t("hwSize")}</th><th scope="col">{t("hwHealth")}</th></tr></thead>
          <tbody>
            {asArr(scan.disks).map((d: any, i: number) => (
              <tr key={i}>
                <td>{d.FriendlyName}</td><td>{d.MediaType}</td><td>{d.BusType}</td>
                <td>{d.Size ? fmtBytes(d.Size) : "-"}</td>
                <td style={{ color: d.HealthStatus === "Healthy" ? "var(--green)" : d.HealthStatus === "Warning" ? "var(--orange)" : d.HealthStatus === "Unhealthy" ? "var(--red)" : undefined }}>{engineText(d.HealthStatus, lang) || "-"}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {asArr(scan.smart).length > 0 && (
          <table className="tbl mt">
            <thead><tr><th scope="col">{t("hwSmartDev")}</th><th scope="col">{t("hwTempC")}</th><th scope="col">{t("hwWearPct")}</th><th scope="col">{t("hwReadErrs")}</th><th scope="col">{t("hwPowerOnHrs")}</th></tr></thead>
            <tbody>
              {asArr(scan.smart).map((s: any, i: number) => (
                <tr key={i}>
                  <td>{s.DeviceId}</td><td>{s.Temperature ?? "n/a"}</td><td>{s.Wear ?? "n/a"}</td>
                  <td>{s.ReadErrorsTotal ?? "n/a"}</td><td>{s.PowerOnHours ?? "n/a"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>

      <div className="grid grid-2 mt">
        <Card title={t("hwBootTimeAnalysis")}>
          {!boot ? (
            <ActionBtn className="btn ghost small" label={t("hwAnalyzeBootHistory")} onRun={async () => setBoot(await api.bootAnalysis())} />
          ) : (
            <table className="tbl">
              <thead><tr><th scope="col">{t("hwBoot")}</th><th scope="col">{t("hwDuration")}</th></tr></thead>
              <tbody>
                {asArr(boot).map((b: any, i: number) => (
                  <tr key={i}><td>{b.time}</td><td>{(b.bootMs / 1000).toFixed(1)} s</td></tr>
                ))}
                {asArr(boot).length === 0 && <tr><td colSpan={2} className="muted">{t("hwNoBootEvents")}</td></tr>}
              </tbody>
            </table>
          )}
        </Card>
        <Card title={t("hwNetworkDiagnostics")}>
          <div className="row">
            <ActionBtn className="btn ghost small" label={t("hwLatencyPacketLoss")} onRun={async () => setNet(await api.networkDiag())} />
            <ActionBtn className="btn ghost small" label={t("hwDnsBenchmark")} onRun={async () => setDns(await api.dnsBenchmark())} />
          </div>
          {net && !net.error && (
            <div className="mt">{t("hwAvg")} <b>{net.avgMs} ms</b> · {t("hwMin")} {net.minMs} · {t("hwMax")} {net.maxMs} · {t("hwLoss")} <b>{net.lossPct}%</b></div>
          )}
          {net?.error && <div className="mt" style={{ color: "var(--yellow)" }}>{net.error}</div>}
          {dns && (
            <table className="tbl mt">
              <tbody>
                {asArr(dns).map((d: any, i: number) => (
                  <tr key={i}><td>{d.server}</td><td>{d.ms != null ? `${d.ms} ms` : <span style={{ color: "var(--yellow)" }}>✘ {d.error ?? "-"}</span>}</td></tr>
                ))}
              </tbody>
            </table>
          )}
        </Card>
      </div>

      {mode === "expert" && (
        <Card title={t("hwFullScanDataExpert")} style={{ marginTop: 14 }}>
          <RawJson label={t("hwCompleteScanJson")} data={scan} />
        </Card>
      )}
    </>
  );
}
