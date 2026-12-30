import React, { useEffect, useRef, useState } from "react";
import { api, fmtAge } from "../api";
import { Card, Spinner, RawJson } from "../components/ui";
import type { Mode } from "../App";
import { useLang } from "../i18n";
import { trackOperation } from "../lib/pendingOperations";

const readFlag = (v: unknown) =>
  v === true || v === "True" ? true : v === false || v === "False" ? false : null;

const interp = (tpl: string, params: Record<string, string>) => {
  let s = tpl;
  for (const [k, v] of Object.entries(params)) s = s.replaceAll(`{${k}}`, v);
  return s;
};

/** Collapse long GUID suffixes (e.g. "...TaskMachineCore{3AECA2AC-...}")
 * down to "...TaskMachineCore{…}" so autorun rows don't wrap to 2-3 lines
 * and blow out the card height. Full name is still available via title=. */
function shortenTaskName(name: string): string {
  const collapsed = name.replace(/\{[0-9A-Fa-f-]{8,}\}/g, "{…}");
  return collapsed.length > 46 ? collapsed.slice(0, 44) + "…" : collapsed;
}

type HostsData = { active: string[]; hoDisabled: string[]; document: string; revision: string };
// Keep the original revision with the text so a remount cannot rebase an
// unsaved edit onto a newer file and bypass the backend conflict check.
let unsavedHosts: { data: HostsData; text: string } | null = null;

function HostsCard({ count, hoDisabledCount, admin }: { count: number; hoDisabledCount: number; admin:boolean }) {
  const { t, lang } = useLang();
  const [data, setData] = useState<HostsData | null>(() => unsavedHosts?.data ?? null);
  const [draft, setDraft] = useState<string | null>(() => unsavedHosts?.text ?? null);
  const [loading, setLoading] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [search, setSearch] = useState("");
  const [tab, setTab] = useState<"active" | "disabled">("active");
  const [domain,setDomain]=useState(""), [address,setAddress]=useState("");
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState("");
  const searchRef = useRef<HTMLInputElement>(null);

  const load = async () => {
    setLoading(true);
    setErr("");
    try {
      // Backend shape: { active, disabled } or { error } when unreadable.
      const d = await api.hostsListAll();
      if (d?.error) throw new Error(String(d.error));
      if (typeof d?.document !== "string" || typeof d.revision !== "string") throw new Error(t("secScanUnavailable"));
      clearSel();
      setData({ active: d.active, hoDisabled: d.disabled, document: d.document, revision: d.revision });
    } catch (e: any) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  };

  const entries = tab === "active" ? (data?.active ?? []) : (data?.hoDisabled ?? []);
  const filtered = search
    ? entries.filter((e) => e.toLowerCase().includes(search.toLowerCase()))
    : entries;

  const toggle = (e: string) =>
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(e)) next.delete(e);
      else next.add(e);
      return next;
    });

  const selectAll = () => setSelected(new Set(filtered.slice(0, 200)));
  const clearSel = () => setSelected(new Set());

  const switchTab = (t: "active" | "disabled") => {
    setTab(t);
    clearSel();
    setSearch("");
  };

  const disableSelected = async () => {
    if (!selected.size) return;
    setBusy(true);
    setErr("");
    try {
      await api.hostsDisableEntries([...selected]);
      clearSel();
      await load();
    } catch (e: any) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  const enableSelected = async () => {
    if (!selected.size) return;
    setBusy(true);
    setErr("");
    try {
      await api.hostsEnableEntries([...selected]);
      clearSel();
      await load();
    } catch (e: any) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  const edit = async (action:"add"|"block"|"remove"|"remove-disabled") => {
    const removing=action.startsWith("remove");
    const value=removing ? [...selected][0] : domain.trim();
    const summary=removing ? `${lang==="de"?"Zeile entfernen":"Remove line"}: ${value}` : `${value} → ${action==="block"?"0.0.0.0":address}`;
    if(!value || !window.confirm(`${summary}?`))return;
    setBusy(true);setErr("");
    try {await api.hostsEdit(action,value,address.trim());setDomain("");setAddress("");clearSel();await load();}
    catch(e){setErr(String(e));}finally{setBusy(false);}
  };
  const activeCount=data?.active.length??count, disabledCount=data?.hoDisabled.length??hoDisabledCount;
  const originalText = data?.document.replace(/^\uFEFF/, "").replace(/\r\n/g, "\n") ?? "";
  const saveDocument = async () => {
    if (!data || draft === null || !window.confirm(lang === "de" ? "Den bearbeiteten Hosts-Dateiinhalt speichern?" : "Save the edited hosts file?")) return;
    const bom = data.document.startsWith("\uFEFF") ? "\uFEFF" : "";
    const text = data.document.includes("\r\n") ? draft.replace(/\n/g, "\r\n") : draft;
    setBusy(true);
    setErr("");
    try {
      await api.hostsSaveDocument(data.revision, bom + text);
      unsavedHosts = null;
      setDraft(null);
      clearSel();
      await load();
    } catch (e) { setErr(String(e)); }
    finally { setBusy(false); }
  };
  const title = `🌐 ${t("secHostsTitle")} (${activeCount} ${t("secHostsActiveWord")}${disabledCount > 0 ? `, ${disabledCount} ${t("secHostsDisabledWord")}` : ""})`;

  return (
    <Card title={title} style={{ marginTop: 14 }}>
      {err && <div style={{ color: "var(--red)", fontSize: 12, marginBottom: 8 }}>{err}</div>}
      {!data ? (
        <div className="row" style={{ gap: 10, alignItems: "center" }}>
          <span className="muted" style={{ fontSize: 13 }}>
            {count} {t("secHostsSummary")} {hoDisabledCount > 0 ? `${hoDisabledCount} ${t("secHostsDisabledBy")}` : ""}
          </span>
          <button className="btn small ghost" onClick={load} disabled={loading}>
            {loading ? t("secHostsLoading") : t("secHostsManage")}
          </button>
        </div>
      ) : draft !== null ? (
        <div>
          <label>
            {lang === "de" ? "Vollständige Hosts-Datei" : "Full hosts file"}
            <textarea className="input mono" rows={14} spellCheck={false} readOnly={!admin || busy}
              style={{ display: "block", width: "100%", boxSizing: "border-box" }}
              value={draft} onChange={e => {
                const text = e.target.value;
                unsavedHosts = text === originalText ? null : { data, text };
                setDraft(text);
              }} />
          </label>
          <p className="muted">{lang === "de" ? "Kommentare, Aliase und Leerzeilen sind editierbar. Speichern erstellt eine rückgängig machbare Revision." : "Comments, aliases and blank lines are editable. Saving creates an undoable revision."}</p>
          <button className="btn small" disabled={!admin || busy || draft === originalText} onClick={saveDocument}>{lang === "de" ? "Speichern" : "Save"}</button>
          <button className="btn small ghost" disabled={busy} onClick={() => {
            if (draft === originalText || window.confirm(lang === "de" ? "Ungespeicherte Änderungen verwerfen?" : "Discard unsaved edits?")) {
              unsavedHosts = null;
              setDraft(null);
              void load();
            }
          }}>{lang === "de" ? "Schließen" : "Close"}</button>
        </div>
      ) : (
        <>
          {/* Tabs */}
          <div className="row" style={{ gap: 6, marginBottom: 10 }}>
            <button
              className={`btn small ${tab === "active" ? "" : "ghost"}`}
              onClick={() => switchTab("active")}
            >
              {t("secHostsActiveTab")} ({data.active.length})
            </button>
            <button
              className={`btn small ${tab === "disabled" ? "" : "ghost"}`}
              onClick={() => switchTab("disabled")}
            >
              {t("secHostsDisabledTab")} ({data.hoDisabled.length})
            </button>
            <div style={{ flex: 1 }} />
            <button className="btn small ghost" disabled={busy || loading} onClick={() => setDraft(originalText)}>
              {lang === "de" ? "Texteditor öffnen" : "Open text editor"}
            </button>
            <button aria-label={t("refresh2")} className="btn small ghost" onClick={load} disabled={loading} title={t("secRefresh")}>
              ↺
            </button>
          </div>

          {/* Search + bulk actions */}
          <div className="row" style={{gap:6,marginBottom:10,flexWrap:"wrap"}}>
            <label>Hostname <input className="input" value={domain} onChange={e=>setDomain(e.target.value)} placeholder="example.org"/></label>
            <label>IP <input className="input" value={address} onChange={e=>setAddress(e.target.value)} placeholder="127.0.0.1"/></label>
            <button className="btn small" disabled={!admin||busy||!domain.trim()||!address.trim()} onClick={()=>edit("add")}>{lang==="de"?"Zuordnen":"Add mapping"}</button>
            <button className="btn small ghost" disabled={!admin||busy||!domain.trim()} onClick={()=>edit("block")}>{lang==="de"?"Domain blockieren":"Block domain"}</button>
            <button className="btn small danger" disabled={!admin||busy||selected.size!==1} onClick={()=>edit(tab==="active"?"remove":"remove-disabled")}>{lang==="de"?"Gewählte Zeile entfernen":"Remove selected line"}</button>
            <button className="btn small ghost" disabled={!admin||busy} onClick={async()=>{
              if(!window.confirm(lang==="de"?"Letzte Änderung an der Hosts-Datei zurücknehmen?":"Undo the last change to the hosts file?"))return;
              setBusy(true);setErr("");try{await api.hostsEdit("undo","");clearSel();await load();}catch(e){setErr(String(e));}finally{setBusy(false);}
            }}>{lang==="de"?"Bearbeitung zurücknehmen":"Undo edit"}</button>
          </div>
          <div className="row" style={{ gap: 6, marginBottom: 8 }}>
            <input
              ref={searchRef}
              className="input"
              aria-label={t("secHostsFilter")} placeholder={t("secHostsFilter")}
              value={search}
              onChange={(e) => { setSearch(e.target.value); clearSel(); }}
              style={{ flex: 1, padding: "4px 8px", fontSize: 12, background: "var(--bg2)", border: "1px solid var(--border)", borderRadius: 4, color: "var(--text)" }}
            />
            <button className="btn small ghost" onClick={selectAll} title={t("secHostsAll")}>
              {t("secHostsAll")}
            </button>
            <button className="btn small ghost" onClick={clearSel} disabled={!selected.size}>
              {t("secHostsClear")}
            </button>
            {tab === "active" && (
              <button
                className="btn small danger"
                onClick={disableSelected}
                disabled={!admin || !selected.size || busy}
              >
                {busy ? "…" : `⛔ ${t("secHostsDisable")} (${selected.size})`}
              </button>
            )}
            {tab === "disabled" && (
              <button
                className="btn small"
                onClick={enableSelected}
                disabled={!admin || !selected.size || busy}
              >
                {busy ? "…" : `↩ ${t("secHostsEnable")} (${selected.size})`}
              </button>
            )}
          </div>

          {/* Entry list */}
          <div
            style={{
              maxHeight: 300,
              overflowY: "auto",
              border: "1px solid var(--border)",
              borderRadius: 4,
              fontSize: 11,
            }}
          >
            {filtered.slice(0, 200).map((entry, i) => (
              <label
                key={i}
                className="row"
                style={{
                  padding: "3px 8px",
                  cursor: "pointer",
                  borderBottom: "1px solid var(--border)",
                  alignItems: "center",
                  gap: 8,
                  opacity: tab === "disabled" ? 0.55 : 1,
                }}
              >
                <input
                  type="checkbox"
                  checked={selected.has(entry)}
                  onChange={() => toggle(entry)}
                  style={{ flexShrink: 0 }}
                />
                <span className="mono" style={{ flex: 1, wordBreak: "break-all" }}>
                  {entry}
                </span>
              </label>
            ))}
            {filtered.length > 200 && (
              <div className="muted" style={{ padding: "4px 8px" }}>
                … {filtered.length - 200} {t("secHostsMore")}
              </div>
            )}
            {filtered.length === 0 && (
              <div className="muted" style={{ padding: 10, textAlign: "center" }}>
                {t("secHostsNoEntries")}{search ? t("secHostsMatchingFilter") : ""}
              </div>
            )}
          </div>

          <div className="muted" style={{ fontSize: 11, marginTop: 5 }}>
            {interp(t("secHostsShowing"), { a: String(Math.min(filtered.length, 200)), b: String(filtered.length) })}
            {selected.size > 0 && ` · ${selected.size} ${t("secHostsSelected")}`}
            {tab === "active" && ` · ${t("secHostsReversible")}`}
          </div>
        </>
      )}
    </Card>
  );
}

const DISABLED_DRIVERS_KEY = "security.disabledDrivers";

export default function Security({ mode, admin, go }: { mode: Mode; admin: boolean; go: (id: string, target?: string) => void }) {
  const { t, lang } = useLang();
  const [sec, setSec] = useState<any | null>(null);
  const [meta, setMeta] = useState<{ time: string; fromCache: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const [loadError, setLoadError] = useState("");
  const [taskBusy, setTaskBusy] = useState<string | null>(null);
  const [taskResult, setTaskResult] = useState<{ text: string; ok: boolean } | null>(null);
  const [taskMsg, setTaskMsg] = useState<{ text: string; ok: boolean } | null>(null);
  const [driverBusy, setDriverBusy] = useState<string | null>(null);
  const [scanBusy, setScanBusy] = useState(false);
  const [scanOut, setScanOut] = useState<{ text: string; ok: boolean } | null>(null);
  // The scan does not report a device's enabled state, so remember which
  // devices were disabled from here to offer "Enable" for them.
  const [disabledDrivers, setDisabledDrivers] = useState<Set<string>>(() => {
    try {
      const v = JSON.parse(localStorage.getItem(DISABLED_DRIVERS_KEY) || "[]");
      return new Set(Array.isArray(v) ? v.filter((x) => typeof x === "string") : []);
    } catch { return new Set(); }
  });
  const markDriver = (id: string, disabled: boolean) =>
    setDisabledDrivers((prev) => {
      const next = new Set(prev);
      if (disabled) next.add(id); else next.delete(id);
      try { localStorage.setItem(DISABLED_DRIVERS_KEY, JSON.stringify([...next])); } catch {}
      return next;
    });

  const quickScan = async () => {
    setScanBusy(true);
    setScanOut(null);
    try { setScanOut({ text: await api.defenderQuickScan(), ok: true }); }
    catch (e: any) { setScanOut({ text: String(e), ok: false }); }
    finally { setScanBusy(false); }
  };

  const load = async (force: boolean) => {
    setBusy(true);
    try {
      const env = await api.securityScan(force);
      if (!env?.data || env.data.error) throw new Error(env?.data?.error || t("secScanUnavailable"));
      setSec(env.data);
      setMeta({ time: env.time, fromCache: env.fromCache });
      setLoadError("");
      return env.data;
    } catch (e) {
      setLoadError(String(e));
      return null;
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    load(false);
  }, []);

  if (!sec)
    return (
      <>
        <h1 className="page-title">{t("secTitle")}</h1>
        {loadError ? <div role="alert">{loadError} <button className="btn small" onClick={() => load(true)} disabled={busy}>{t("secRefresh")}</button></div>
          : <><Spinner /> <span className="muted">{t("secInspecting")}</span></>}
      </>
    );

  const d = loadError || sec.defender?.error != null ? {} : sec.defender ?? {};
  const light = (on: boolean) => (
    <span style={{ color: on ? "var(--green)" : "var(--red)", fontWeight: 700 }}>
      {on ? `✓ ${t("secOn")}` : `✗ ${t("secOff")}`}
    </span>
  );

  const fwArr: any[] = loadError ? [] : Array.isArray(sec.firewall) ? sec.firewall : [sec.firewall];
  const fwMap: Record<string, any> = Object.fromEntries(fwArr.filter(f => f?.Name && f.error == null).map((f: any) => [f.Name, f]));

  const defenderRows = [
    {
      label: t("secRealTime"),
      on: readFlag(d.RealTimeProtectionEnabled),
      toggle: (v: boolean) => api.defenderSetRealtime(v).then(() => load(true)),
      offConfirm: t("secRealtimeOffConfirm"),
      canToggle: true,
    },
    {
      label: t("secCloud"),
      // MAPSReporting is a level (0 = off, 1 = basic, 2 = advanced), not a bool.
      on: [0, 1, 2, "0", "1", "2"].includes(d.MAPSReporting) ? Number(d.MAPSReporting) > 0 : null,
      toggle: (v: boolean) => api.defenderSetCloud(v).then(() => load(true)),
      offConfirm: t("secCloudOffConfirm"),
      canToggle: true,
    },
    {
      label: t("secTamper"),
      on: readFlag(d.IsTamperProtected),
      toggle: null,
      canToggle: false,
    },
    { label: t("secFwDomain"),  on: readFlag(fwMap["Domain"]?.Enabled),  toggle: null, canToggle: false },
    { label: t("secFwPrivate"), on: readFlag(fwMap["Private"]?.Enabled), toggle: null, canToggle: false },
    { label: t("secFwPublic"),  on: readFlag(fwMap["Public"]?.Enabled),  toggle: null, canToggle: false },
  ];

  const drivers = sec.unsigned_drivers;
  const susDrivers: any[] | null = !loadError && drivers?.error == null && Array.isArray(drivers?.items)
    ? drivers.items : null;
  // PowerShell emits a single result as a bare object, an error as {error}.
  const rows = (v: any): any[] => Array.isArray(v) ? v : v && typeof v === "object" && !v.error ? [v] : [];
  const startupItems: any[] = rows(sec.autoruns?.startup_folder);
  const taskItems: any[]    = rows(sec.autoruns?.tasks_nonms);
  // Startup-folder entries are files, not scheduled tasks: they are listed
  // separately and managed in the Startup tool, never via the task API.
  const susAutoruns = taskItems;
  const taskError = sec.autoruns?.tasks_nonms?.error
    || (sec.autoruns?.tasks_nonms === undefined ? t("secTaskStateUnavailable") : "");
  const operationBusy = busy || taskBusy !== null || driverBusy !== null;
  const retry = <button className="btn small ghost" disabled={operationBusy} onClick={() => load(true)}>↻ {t("secRefresh")}</button>;

  return (
    <>
      <h1 className="page-title">🛡 {t("secTitle")}</h1>
      <div className="page-sub">{t("secSub")}</div>

      <div className="row" style={{ gap: 8, marginBottom: 12 }}>
        <button className="btn small" disabled={operationBusy} onClick={() => load(true)}>
          {busy ? <Spinner /> : `⟳ ${t("secRefresh")}`}
        </button>
        <button className="btn small ghost" disabled={scanBusy} onClick={quickScan}>
          {scanBusy ? <><Spinner /> {t("secQuickScanRunning")}</> : t("secQuickScan")}
        </button>
        {meta && (
          <span className="muted" style={{ fontSize: 12, alignSelf: "center" }}>
            {t("dataAsOf").replace("{age}", fmtAge(meta.time, lang))}{meta.fromCache ? ` (${t("fromCacheTag")})` : ""}
          </span>
        )}
      </div>
      {scanOut && (
        <div role={scanOut.ok ? "status" : "alert"} style={{ marginBottom: 10, fontSize: 13, color: scanOut.ok ? "var(--green)" : "var(--red)" }}>
          {scanOut.ok ? "✓" : "✗"} {scanOut.text}
        </div>
      )}

      {sec.error && (
        <div style={{ color: "var(--red)", marginBottom: 10, fontSize: 13 }}>⚠ {sec.error}</div>
      )}
      {loadError && <div role="alert" style={{ color: "var(--red)", marginBottom: 10 }}>{t("secScanStale")} {loadError}</div>}

      <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12, alignItems: "start" }}>
        {/* Defender + Firewall */}
        <Card title={`🛡️ ${t("secDefenderTitle")}`}>
          {defenderRows.map(r => (
            <div key={r.label} className="row" style={{ justifyContent: "space-between", padding: "6px 0", borderBottom: "1px solid var(--border)", fontSize: 13, alignItems: "center" }}>
              <span className="muted">{r.label}</span>
              <div className="row" style={{ gap: 8, alignItems: "center" }}>
                {r.on === null ? <span className="muted">{t("startupUnknownState")}</span> : light(r.on)}
                {/* Turning protection off is Expert-only and always confirmed. */}
                {r.canToggle && (!r.on || mode === "expert") && (
                  <button
                    className="btn small ghost"
                    style={r.on === null ? undefined : { fontSize: 11, padding: "2px 8px", color: r.on ? "var(--red)" : "var(--green)", borderColor: r.on ? "var(--red)" : "var(--green)" }}
                    disabled={operationBusy || r.on === null || !admin}
                    title={!admin ? t("adminRequired") : undefined}
                    onClick={async () => {
                    if (r.on && r.offConfirm && !window.confirm(r.offConfirm)) return;
                    setBusy(true);
                    try { if (r.toggle) await r.toggle(!r.on); }
                    catch (e: any) { setTaskMsg({ text: String(e), ok: false }); }
                    finally { setBusy(false); }
                  }}
                  >
                    {r.on ? t("secDisable") : t("secEnable")}
                  </button>
                )}
                {r.canToggle && r.on && mode !== "expert" && (
                  <span className="muted" style={{ fontSize: 10 }} title={t("secDisableExpertOnly")}>🔒</span>
                )}
              </div>
            </div>
          ))}
          {defenderRows.some(r => r.on === null) && retry}
        </Card>

        {/* Drivers */}
        <Card title={`⚠️ ${t("secDriversTitle")} (${susDrivers?.length ?? "—"})`}>
          {!susDrivers ? <span className="muted">{t("startupUnknownState")} {retry}</span> : susDrivers.length === 0 ? (
            <span className="muted" style={{ fontSize: 13 }}>✓ {t("secNoSuspiciousDrivers")}</span>
          ) : (
            <>
              <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-start", gap: 8, marginBottom: 6 }}>
                <div className="muted" style={{ fontSize: 11 }}>
                  {t("secDriversExplain")}
                </div>
                <button
                  className="btn small ghost"
                  style={{ fontSize: 11, flexShrink: 0, whiteSpace: "nowrap" }}
                  onClick={async () => {
                    try {
                      await api.driversOpenDevmgr();
                      setTaskMsg({ text: t("secDevMgrOpened"), ok: true });
                    } catch (e: any) {
                      setTaskMsg({ text: String(e), ok: false });
                    }
                  }}
                >
                  {t("secOpenDevMgr")}
                </button>
              </div>
              <div style={{ maxHeight: 280, overflowY: "auto" }}>
                {susDrivers.map((raw: any, i: number) => {
                  const dr = typeof raw === "string" ? { device: raw } : raw ?? {};
                  const label = dr.device || dr.name || t("secUnknownDriver");
                  const deviceId: string = dr.deviceId || "";
                  const rowBusy = driverBusy === deviceId;
                  const isOff = !!deviceId && disabledDrivers.has(deviceId);
                  const run = async (
                    action: (id: string) => Promise<string>,
                    confirmMsg: string | null,
                    busyLabel: string,
                    after?: () => void
                  ) => {
                    if (!deviceId) {
                      setTaskMsg({ text: `No device instance ID for "${label}", open Device Manager instead.`, ok: false });
                      return;
                    }
                    if (confirmMsg && !window.confirm(confirmMsg)) return;
                    setDriverBusy(deviceId);
                    try {
                      const msg = await action(deviceId);
                      after?.();
                      setTaskMsg({ text: `${busyLabel} "${label}": ${msg}`, ok: true });
                      await load(true);
                    } catch (e: any) {
                      setTaskMsg({ text: String(e), ok: false });
                    } finally {
                      setDriverBusy(null);
                    }
                  };
                  return (
                    <div key={deviceId || i} className="row" style={{ fontSize: 12, padding: "6px 0", borderBottom: "1px solid var(--border)", gap: 8, alignItems: "center" }}>
                      <div style={{ flex: 1, minWidth: 0 }} title={deviceId || label}>
                        <div style={{ fontWeight: 600, color: "var(--orange)", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                          {label}
                        </div>
                        <div className="muted" style={{ fontSize: 11, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                          {dr.manufacturer || t("secUnknownMfr")}{dr.deviceClass ? ` · ${dr.deviceClass}` : ""}
                        </div>
                      </div>
                      <div className="row" style={{ gap: 6, flexShrink: 0 }}>
                        {isOff ? (
                          <button
                            className="btn small ghost"
                            style={{ fontSize: 11 }}
                            disabled={operationBusy || !admin}
                            title={!admin ? t("adminRequired") : undefined}
                            onClick={() => run(api.securityEnableDriver, null, t("secEnabledDriverAction"), () => markDriver(deviceId, false))}
                          >
                            {rowBusy ? "…" : t("secEnable")}
                          </button>
                        ) : (
                          <button
                            className="btn small ghost"
                            style={{ fontSize: 11 }}
                            disabled={operationBusy || !deviceId || !admin}
                            title={!admin ? t("adminRequired") : undefined}
                            onClick={() => run(api.securityDisableDriver, interp(t("secDriverDisableConfirm"), { label }), t("secDisabledAction"), () => markDriver(deviceId, true))}
                          >
                            {rowBusy ? "…" : t("secDisable")}
                          </button>
                        )}
                        <button
                          className="btn small ghost danger"
                          style={{ fontSize: 11 }}
                          disabled={operationBusy || !deviceId || !admin}
                          title={!admin ? t("adminRequired") : undefined}
                          onClick={() =>
                            run(
                              api.securityRemoveDriver,
                              interp(t("secRemoveConfirm"), { label }),
                              t("secRemovedAction"),
                              () => markDriver(deviceId, false)
                            )
                          }
                        >
                          {rowBusy ? "…" : t("secRemove")}
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          )}
        </Card>
      </div>

      {taskMsg && (
        <div style={{ marginTop: 12, padding: "8px 12px", borderRadius: 6, fontSize: 13,
          background: taskMsg.ok ? "rgba(80,200,120,0.08)" : "rgba(255,80,80,0.08)",
          border: `1px solid ${taskMsg.ok ? "var(--green)" : "var(--red)"}`,
          color: taskMsg.ok ? "var(--green)" : "var(--red)",
          display: "flex", gap: 10, alignItems: "center" }}>
          <span>{taskMsg.ok ? "✓" : "✗"}</span>
          <span style={{ flex: 1 }}>{taskMsg.text}</span>
          <button onClick={() => setTaskMsg(null)} style={{ background: "none", border: "none", cursor: "pointer", color: "inherit", fontSize: 16 }}>×</button>
        </div>
      )}

      <div style={{ marginTop: 12, display: "grid", gridTemplateColumns: "1fr 1fr", gap: 12, alignItems: "start" }}>
        {/* Autoruns */}
        <Card title={`📋 ${t("secAutorunsTitle")} (${susAutoruns.length})`}>
          <p className="muted" style={{ fontSize: 12, margin: "0 0 10px", lineHeight: 1.5 }}>{t("secTasksExplain")}</p>
          {taskResult && <div role={taskResult.ok ? "status" : "alert"} style={{ color: taskResult.ok ? "var(--green)" : "var(--red)", fontSize: 12, marginBottom: 10, overflowWrap: "anywhere" }}>{taskResult.text}</div>}
          {taskError ? <div role="alert" style={{ color: "var(--red)", fontSize: 12 }}>{String(taskError)}</div> : susAutoruns.length === 0 ? (
            <span className="muted" style={{ fontSize: 13 }}>✓ {t("secNoAutoruns")}</span>
          ) : (
            <div style={{ maxHeight: 360, overflowY: "auto" }}>
              {susAutoruns.map((a: any) => {
                const taskName = a.TaskName ?? a.Name ?? a.name ?? "";
                const taskPath = a.TaskPath ?? "\\";
                const isDisabled = a.State === "Disabled";
                const knownState = isDisabled || ["Ready", "Running", "Queued"].includes(a.State);
                const taskId = JSON.stringify([taskPath, taskName]);
                return (
                  <div key={taskId} className="row" aria-busy={taskBusy === taskId} style={{ padding: "6px 0", borderBottom: "1px solid var(--border)", gap: 8, alignItems: "center" }}>
                    <div style={{ flex: 1, minWidth: 0 }} title={taskName}>
                      <div style={{ fontWeight: 600, fontSize: 12, color: isDisabled ? "var(--muted)" : undefined, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                        {shortenTaskName(taskName)}
                      </div>
                      <div className="muted" style={{ fontSize: 11, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>{taskPath}</div>
                    </div>
                    <span style={{ fontSize: 10, color: isDisabled || !knownState ? "var(--muted)" : "var(--green)", flexShrink: 0 }}>
                      {!knownState ? t("diagUnknown") : isDisabled ? t("secDisabled") : t("secEnabled")}
                    </span>
                    <button
                      className="btn small ghost"
                      style={{ fontSize: 11, flexShrink: 0, color: isDisabled ? "var(--green)" : "var(--red)", borderColor: isDisabled ? "var(--green)" : "var(--red)" }}
                      disabled={operationBusy || !!loadError || !knownState || !taskName || !admin}
                      title={!admin ? t("adminRequired") : !knownState ? t("secTaskStateUnavailable") : undefined}
                      onClick={() => trackOperation(async () => {
                        setBusy(true);
                        setTaskBusy(taskId);
                        setTaskResult(null);
                        try {
                          if (isDisabled) await api.enableScheduledTask(taskPath, taskName);
                          else await api.disableScheduledTask(taskPath, taskName);
                          const refreshed = await load(true);
                          const current = rows(refreshed?.autoruns?.tasks_nonms).find((task: any) =>
                            task.TaskPath === taskPath && task.TaskName === taskName);
                          const matches = isDisabled
                            ? ["Ready", "Running", "Queued"].includes(current?.State)
                            : current?.State === "Disabled";
                          if (!matches) throw new Error(t("secTaskRefreshFailed"));
                          setTaskResult({ text: interp(isDisabled ? t("secEnabledAction") : t("secDisabledAction2"), { name: taskName }), ok: true });
                        } catch (e: any) {
                          setTaskResult({ text: `${taskPath}${taskName}: ${String(e)}`, ok: false });
                        } finally {
                          setTaskBusy(null);
                          setBusy(false);
                        }
                      })}
                    >
                      {taskBusy === taskId ? t("secTaskUpdating") : isDisabled ? t("secEnable") : t("secDisable")}
                    </button>
                  </div>
                );
              })}
            </div>
          )}
          {sec.autoruns?.startup_folder?.error && <div role="alert" style={{ color: "var(--red)", marginTop: 10 }}>{String(sec.autoruns.startup_folder.error)}</div>}
          {startupItems.length > 0 && (
            <div style={{ marginTop: 12 }}>
              <div style={{ fontWeight: 600, fontSize: 12, marginBottom: 4 }}>📂 {t("secStartupFolderTitle")} ({startupItems.length})</div>
              <div className="muted" style={{ fontSize: 11, marginBottom: 6 }}>{t("secStartupFolderHint")}</div>
              {startupItems.map((a: any, i: number) => (
                <div key={a.FullName ?? i} className="mono" title={a.FullName ?? a.Name} style={{ fontSize: 11, padding: "3px 0", borderBottom: "1px solid var(--border)", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                  {a.Name ?? a.name ?? a.FullName}
                </div>
              ))}
              <button className="btn small ghost" style={{ marginTop: 8, fontSize: 11 }} onClick={() => go("startup")}>
                {t("secOpenStartup")}
              </button>
            </div>
          )}
        </Card>

        {/* Hosts file */}
        <HostsCard
          admin={admin}
          count={sec.hosts?.active?.length ?? 0}
          hoDisabledCount={sec.hosts?.disabled?.length ?? 0}
        />
      </div>

      {mode === "expert" && sec && (
        <Card title={t("secRawJson")} style={{ marginTop: 12 }}>
          <RawJson data={sec} />
        </Card>
      )}
    </>
  );
}
