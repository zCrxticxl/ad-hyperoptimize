import React, { useEffect, useRef, useState } from "react";
import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { getVersion } from "@tauri-apps/api/app";
import { api } from "../api";
import { trackOperation } from "../lib/pendingOperations";
import { Card, ErrorBanner, Spinner } from "../components/ui";
import { engineText } from "../lib/engineText";
import { useLang } from "../i18n";

// ─── Self-Update Card ─────────────────────────────────────────────────────────

type UpdateStatus = "idle" | "checking" | "up_to_date" | "available" | "downloading" | "ready" | "error";

function SelfUpdateCard() {
  const { t } = useLang();
  const [status, setStatus] = useState<UpdateStatus>("idle");
  const [currentVer, setCurrentVer] = useState("…");
  const [newVer, setNewVer]         = useState("");
  const [notes, setNotes]           = useState("");
  const [progress, setProgress]     = useState(0);
  const [errMsg, setErrMsg]         = useState("");
  const updateRef = useRef<any>(null);

  // Auto-check on mount so the install CTA is ready without an extra click.
  useEffect(() => {
    getVersion().then(setCurrentVer).catch(() => {});
    checkUpdate();
  }, []);

  const checkUpdate = async () => {
    setStatus("checking"); setErrMsg(""); setNotes(""); setNewVer(""); setProgress(0);
    try {
      const update = await check();
      if (update) {
        updateRef.current = update;
        setNewVer(update.version);
        setNotes(update.body ?? "");
        setStatus("available");
      } else {
        setStatus("up_to_date");
      }
    } catch (e: any) {
      const msg = String(e);
      // Network/DNS/404 → update server not yet live; show a calm message instead
      // of the raw Tauri plugin error which confuses end users.
      const isNoServer =
        msg.includes("fetch") || msg.includes("release JSON") ||
        msg.includes("404") || msg.includes("network") ||
        msg.includes("connect") || msg.includes("ENOTFOUND");
      setErrMsg(isNoServer
        ? "No update server reachable, you are on the latest available build."
        : msg);
      setStatus("error");
    }
  };

  const installUpdate = async () => {
    const update = updateRef.current;
    if (!update) return;
    setStatus("downloading"); setProgress(0);
    try {
      let downloaded = 0, total = 0;
      await trackOperation(() => update.downloadAndInstall((evt: any) => {
        switch (evt.event) {
          case "Started":   total = evt.data.contentLength ?? 0; break;
          case "Progress":  downloaded += evt.data.chunkLength; setProgress(total > 0 ? Math.round(downloaded / total * 100) : 0); break;
          case "Finished": break;
        }
      }));
      setStatus("ready");
    } catch (e: any) {
      setErrMsg(String(e));
      setStatus("error");
    }
  };

  const statusColor: Record<UpdateStatus, string> = {
    idle: "var(--muted)", checking: "var(--accent)", up_to_date: "var(--green)",
    available: "var(--accent)", downloading: "var(--accent)", ready: "var(--green)",
    // yellow instead of red: "no server" is informational, not an app crash
    error: errMsg.includes("No update server") ? "var(--muted)" : "var(--red)",
  };
  const statusLabel: Record<UpdateStatus, string> = {
    idle: "", checking: t("updChecking"), up_to_date: t("updUpToDate"),
    available: t("updAvailable").replace("{ver}", () => newVer),
    downloading: t("updDownloading").replace("{pct}", () => String(progress)),
    ready: t("updReady"), error: t("updError").replace("{err}", () => errMsg),
  };

  return (
    <Card title={"⟳ AD HyperOptimize · " + t("updatesTitle")} style={{ marginBottom: 14 }}>
      <div className="row" style={{ alignItems: "center", gap: 16, marginBottom: 10 }}>
        <div>
          <span className="muted" style={{ fontSize: 12 }}>{t("updCurrentVersion")} </span>
          <span className="mono" style={{ fontWeight: 700 }}>v{currentVer}</span>
        </div>
        {newVer && (
          <div>
            <span className="muted" style={{ fontSize: 12 }}>{t("colAvailable")} </span>
            <span className="mono" style={{ fontWeight: 700, color: "var(--accent)" }}>v{newVer}</span>
          </div>
        )}
        {status !== "idle" && status !== "checking" && (
          <span style={{ fontSize: 12, color: statusColor[status] }}>{statusLabel[status]}</span>
        )}
      </div>

      {status === "downloading" && (
        <div style={{ background: "var(--bg2)", borderRadius: 4, height: 6, marginBottom: 10 }}>
          <div style={{ background: "var(--accent)", width: `${progress}%`, height: "100%", borderRadius: 4, transition: "width 0.2s" }} />
        </div>
      )}

      {notes && status === "available" && (
        <div className="muted mono" style={{ fontSize: 11, marginBottom: 10, padding: 8, background: "var(--bg2)", borderRadius: 4, whiteSpace: "pre-wrap", maxHeight: 80, overflowY: "auto" }}>
          {notes}
        </div>
      )}

      <div className="row" style={{ gap: 8 }}>
        <button className="btn small" onClick={checkUpdate} disabled={status === "checking" || status === "downloading"}>
          {status === "checking" ? <><Spinner /> {t("updChecking")}</> : t("updCheckBtn")}
        </button>
        {status === "available" && (
          <button className="btn small glow" onClick={installUpdate}>{t("updDownloadBtn")}</button>
        )}
        {status === "ready" && (
          <button className="btn small glow" onClick={() => relaunch()}>{t("updRestartBtn")}</button>
        )}
      </div>
    </Card>
  );
}

type AppRow = {
  name: string; id: string; version: string; available: string;
  source: string; publisher: string; location: string; targetable: boolean;
};
type RowStatus = { state: "idle" | "updating" | "done" | "error"; msg?: string };

export default function Updates({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const [apps, setApps]           = useState<AppRow[]>([]);
  const [appsMeta, setAppsMeta]   = useState<{ count: number } | null>(null);
  const [scanBusy, setScanBusy]   = useState(false);
  const [scanErr, setScanErr]     = useState("");
  const [rowStatus, setRowStatus] = useState<Record<string, RowStatus>>({});
  const [allBusy, setAllBusy]     = useState(false);
  const [allLog, setAllLog]       = useState<string[]>([]);
  const logRef = useRef<HTMLDivElement>(null);
  const [drivers, setDrivers]     = useState<any | null>(null);
  const [drvBusy, setDrvBusy]     = useState(false);
  const [drvResult, setDrvResult] = useState<any | null>(null);
  const [confirmDrv, setConfirmDrv] = useState(false);
  const [drvSel, setDrvSel]       = useState<Set<string>>(new Set());
  const allDrvSelected = drivers?.count > 0 && drvSel.size === drivers.drivers.length;
  const selectDrivers = (next: Set<string>) => { setDrvSel(next); setConfirmDrv(false); };
  const [drvInstalling, setDrvInstalling] = useState(false);
  const [gpu, setGpu]             = useState<any | null>(null);

  const pushLog = (msg: string) => {
    setAllLog(l => [...l, `[${new Date().toLocaleTimeString()}] ${msg}`]);
    setTimeout(() => logRef.current?.scrollTo({ top: 9999, behavior: "smooth" }), 50);
  };
  const setRow = (id: string, s: RowStatus) => setRowStatus(prev => ({ ...prev, [id]: s }));

  const latestScan = useRef(0);
  const scanApps = async () => {
    const id = ++latestScan.current;
    setScanBusy(true); setScanErr(""); setRowStatus({});
    try {
      const r: any = await api.scanAppUpdates();
      if (id !== latestScan.current) return;
      setApps(r.apps ?? []); setAppsMeta({ count: r.count ?? 0 });
    } catch (e: any) {
      if (id === latestScan.current) { setScanErr(String(e)); setApps([]); setAppsMeta(null); }
    } finally { if (id === latestScan.current) setScanBusy(false); }
  };

  useEffect(() => { scanApps(); api.gpuVendor().then(setGpu).catch(() => {}); }, []);

  const updateOne = async (a: AppRow) => {
    setRow(a.id, { state: "updating" });
    pushLog(`▶ Updating ${a.name} (${a.id})…`);
    try {
      const r: any = await api.updateApps(a.id);
      const lastLine = (r.log ?? "").split("\n").filter(Boolean).pop() ?? "done";
      setRow(a.id, { state: "done", msg: lastLine });
      pushLog(`✔ ${a.name}: ${lastLine}`);
    } catch (e: any) {
      const msg = String(e);
      setRow(a.id, { state: "error", msg });
      pushLog(`✘ ${a.name}: ${msg}`);
    }
  };

  const updateAll = async () => {
    setAllBusy(true); setAllLog([]);
    pushLog("▶ winget upgrade --all…");
    try {
      const r: any = await api.updateApps();
      (r.log ?? "").split("\n").filter(Boolean).forEach((l: string) => pushLog(l));
      pushLog(`✔ ${t("updatesAllDone")}`);
      await scanApps();
    } catch (e: any) { pushLog(`✘ ${e}`); }
    finally { setAllBusy(false); }
  };

  const scanDrivers = async () => {
    setDrvBusy(true); setDrivers(null); setDrvResult(null); selectDrivers(new Set());
    try { setDrivers(await api.scanDriverUpdates()); }
    catch (e: any) { setDrivers({ error: String(e) }); }
    finally { setDrvBusy(false); }
  };

  const anyRowUpdating = Object.values(rowStatus).some(s => s.state === "updating");
  const doneCount      = Object.values(rowStatus).filter(s => s.state === "done").length;
  const updatingCount  = Object.values(rowStatus).filter(s => s.state === "updating").length;

  return (
    <>
      <h1 className="page-title">{t("updatesTitle")}</h1>
      <div className="page-sub">{t("updatesSub")}</div>

      <SelfUpdateCard />

      {/* App Updates */}
      <Card title={`${t("updatesAppTitle")} ${appsMeta != null ? `(${appsMeta.count})` : ""}`}>

        {/* Status banner */}
        {(allBusy || anyRowUpdating) && (
          <div style={{
            background: "var(--accent)11", border: "1px solid var(--accent)44",
            borderRadius: 8, padding: "10px 14px", marginBottom: 12,
            display: "flex", alignItems: "center", gap: 10,
          }}>
            <Spinner />
            <span style={{ fontWeight: 600 }}>
              {allBusy ? t("updatesUpdatingAll") : `${updatingCount} ${t("updatesUpdatingN")}`}
            </span>
            <span className="muted" style={{ fontSize: 12 }}>{t("updatesTakesTime")}</span>
          </div>
        )}
        {doneCount > 0 && !anyRowUpdating && !allBusy && (
          <div style={{ color: "var(--green)", marginBottom: 10, fontWeight: 600, fontSize: 13 }}>
            ✔ {doneCount} {t("updatesDoneN")}
          </div>
        )}

        {scanBusy && <><Spinner /> <span className="muted">{t("updatesScanning")}</span></>}
        <ErrorBanner msg={engineText(scanErr, lang)} onRetry={scanBusy ? undefined : scanApps} />
        {!scanBusy && apps.length === 0 && appsMeta && (
          <div className="muted">{t("updatesAllCurrent")}</div>
        )}

        {apps.length > 0 && (
          <>
            <table className="tbl">
              <thead>
                <tr>
                  <th scope="col">{t("colApp")}</th>
                  <th scope="col">{t("colInstalled")}</th>
                  <th scope="col">{t("colAvailable")}</th>
                  <th scope="col">{t("colSource")}</th>
                  <th scope="col">{t("colPath")}</th>
                  <th scope="col" style={{ width: 160 }}></th>
                </tr>
              </thead>
              <tbody>
                {apps.map((a) => {
                  const rs = rowStatus[a.id] ?? { state: "idle" };
                  return (
                    <tr key={a.id}>
                      <td>
                        <div style={{ fontWeight: 500 }}>{a.name}</div>
                        {a.publisher && <div className="muted" style={{ fontSize: 11 }}>{a.publisher}</div>}
                        <div className="mono muted" style={{ fontSize: 10 }}>{a.id}</div>
                      </td>
                      <td className="muted">{a.version}</td>
                      <td style={{ color: "var(--cyan)", fontWeight: 600 }}>{a.available}</td>
                      <td className="muted">{a.source || "-"}</td>
                      <td style={{ maxWidth: 180 }}>
                        {a.location ? (
                          <button type="button"
                            className="mono text-action"
                            style={{ color: "var(--accent)", cursor: "pointer", fontSize: 10, wordBreak: "break-all" }}
                            title={a.location}
                            onClick={() => api.openPath(a.location)}
                          >
                            📂 {a.location}
                          </button>
                        ) : (
                          <span className="muted" style={{ fontSize: 11 }}>
                            {a.source === "msstore" ? "Store" : "-"}
                          </span>
                        )}
                      </td>
                      <td>
                        {rs.state === "idle" && (
                          a.targetable ? (
                            <button className="btn small" disabled={anyRowUpdating || allBusy} onClick={() => updateOne(a)}>
                              ⟳ Update
                            </button>
                          ) : (
                            <span className="muted" style={{ fontSize: 11 }}>{t("updatesViaAll")}</span>
                          )
                        )}
                        {rs.state === "updating" && (
                          <span style={{ display: "flex", alignItems: "center", gap: 6 }}>
                            <Spinner /><span className="muted" style={{ fontSize: 11 }}>{t("updatesRowRunning")}</span>
                          </span>
                        )}
                        {rs.state === "done" && (
                          <span style={{ color: "var(--green)", fontSize: 12 }}>{t("updatesRowDone")}</span>
                        )}
                        {rs.state === "error" && (
                          <span style={{ color: "var(--red)", fontSize: 11 }} title={rs.msg}>{t("updatesRowError")}</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>

            <div style={{ display: "flex", gap: 10, marginTop: 12, alignItems: "center", flexWrap: "wrap" }}>
              <button className="btn" disabled={allBusy || anyRowUpdating} onClick={updateAll}>
                {allBusy ? <><Spinner /> {t("updatesUpdatingAll")}</> : `⟳ ${t("updatesAllBtn")} (${apps.length})`}
              </button>
              <button className="btn ghost" onClick={scanApps} disabled={scanBusy || allBusy || anyRowUpdating}>
                {t("rescan")}
              </button>
              {!admin && <span className="muted" style={{ fontSize: 12 }}>{t("updatesAdminHint")}</span>}
            </div>

            {allLog.length > 0 && (
              <div ref={logRef} className="mono muted" style={{
                marginTop: 12, background: "var(--card2)",
                border: "1px solid var(--border)", borderRadius: 6,
                padding: "10px 12px", fontSize: 11, lineHeight: 1.7,
                maxHeight: 180, overflowY: "auto",
              }}>
                {allLog.map((l, i) => (
                  <div key={i} style={{ color: l.includes("✔") ? "var(--green)" : l.includes("✘") ? "var(--red)" : undefined }}>{l}</div>
                ))}
              </div>
            )}
          </>
        )}
      </Card>

      {/* Driver Updates */}
      <div className="mt">
        <Card title={`${t("updatesDriverTitle")}${drivers?.count != null ? ` (${drivers.count})` : ""}`}>
          {!drivers && !drvBusy && (
            <button className="btn ghost" onClick={scanDrivers}>{t("updatesCheckDrivers")}</button>
          )}
          {drvBusy && <><Spinner /> <span className="muted">{t("updatesDriverScanning")}</span></>}
          {drivers?.error && (
            <div style={{ color: "var(--yellow)" }}>
              {String(drivers.error)}{" "}
              <button aria-label={t("refresh2")} className="btn small ghost" onClick={scanDrivers} disabled={drvBusy}>↻</button>
            </div>
          )}
          {drivers?.count === 0 && <div className="muted">{t("updatesNoDrivers")}</div>}
          {drivers?.count > 0 && (
            <>
              <table className="tbl">
                <thead><tr><th scope="col"><input type="checkbox" aria-label={t("updatesSelectAll")} title={t("updatesSelectAll")} checked={allDrvSelected} disabled={drvInstalling}
                  onChange={() => selectDrivers(allDrvSelected ? new Set() : new Set(drivers.drivers.map((d: any) => d.id)))} /></th><th scope="col">{t("colDriver")}</th><th scope="col">{t("colManufacturer")}</th><th scope="col">{t("colDate")}</th><th scope="col">{t("colSize")}</th></tr></thead>
                <tbody>
                  {drivers.drivers.map((d: any, i: number) => (
                    <tr key={i}>
                      <td><input type="checkbox" aria-label={d.title} checked={drvSel.has(d.id)} disabled={drvInstalling} onChange={() => {
                        const next = new Set(drvSel);
                        next.has(d.id) ? next.delete(d.id) : next.add(d.id);
                        selectDrivers(next);
                      }} /></td>
                      <td>{d.title}</td>
                      <td className="muted">{d.manufacturer}</td>
                      <td className="muted">{d.verDate}</td>
                      <td className="muted">{d.sizeMb} MB</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <div style={{ display: "flex", gap: 10, marginTop: 12, flexWrap: "wrap", alignItems: "center" }}>
                {!confirmDrv ? (
                  <button className="btn" disabled={!admin || drvSel.size === 0} onClick={() => setConfirmDrv(true)}>
                    {drvSel.size} {t("updatesDriverInstallBtn")}
                  </button>
                ) : (
                  <>
                    <span style={{ color: "var(--yellow)", fontSize: 13 }}>
                      {t("updatesDriverConfirm")} {drvSel.size} {t("updatesDriverQuestion")}
                    </span>
                    <span className="muted" style={{ fontSize: 12 }}>{t("updatesDriverRpNote")}</span>
                    <button className="btn danger" disabled={drvInstalling || !admin} onClick={async () => {
                      setDrvInstalling(true); setDrvResult(null);
                      try { setDrvResult(await api.installDriverUpdates([...drvSel])); }
                      catch (e: any) { setDrvResult({ error: String(e) }); }
                      finally { setDrvInstalling(false); setConfirmDrv(false); }
                    }}>{drvInstalling ? <Spinner /> : t("install")}</button>
                    <button className="btn ghost" disabled={drvInstalling} onClick={() => setConfirmDrv(false)}>{t("cancel")}</button>
                  </>
                )}
                {!admin && <span className="muted" style={{ fontSize: 12 }}>{t("updatesAdminNeeded")}</span>}
              </div>
            </>
          )}
          {drvResult && !drvResult.error && (
            <div style={{ marginTop: 10 }}>
              <div style={{ color: drvResult.overall === "Succeeded" ? "var(--green)" : "var(--yellow)", fontWeight: 600 }}>{engineText(drvResult.overall, lang)} ({drvResult.installed}/{(drvResult.results ?? []).length})</div>
              {(drvResult.results ?? []).map((r: any, i: number) => (
                <div key={i} className="mono muted" style={{ fontSize: 11 }}>{engineText(r.result, lang)} · {r.title}</div>
              ))}
              {drvResult.rebootRequired && (
                <div style={{ color: "var(--yellow)", fontWeight: 600, marginTop: 8 }}>{t("updatesReboot")}</div>
              )}
            </div>
          )}
          {drvResult?.error && <div style={{ color: "var(--red)", marginTop: 8 }}>{engineText(drvResult.error, lang)}</div>}
        </Card>
      </div>

      {/* GPU driver hint */}
      {gpu?.vendor && gpu.vendor !== "unknown" && (
        <div className="mt">
          <Card title={t("updatesGpuTitle")}>
            <div className="muted" style={{ marginBottom: 10 }}>
              {t("updatesGpuNote")} <b style={{ color: "var(--text)" }}>{gpu.gpus}</b> {t("updatesGpuNote2")}
            </div>
            <button className="btn ghost small" onClick={() => api.openPath(gpu.url)}>
              {gpu.vendor} {t("updatesGpuOpen")}
            </button>
          </Card>
        </div>
      )}
    </>
  );
}
