import React, { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { api } from "../api";
import { activityLog, ActivityStatus, mergeProcesses } from "../lib/activityLog";
import { TKey, useLang } from "../i18n";
import "./activityLog.css";

const commandLabels: Record<string, TKey> = {
  cmd_analyze: "logSystem", cmd_full_scan: "logSystem", cmd_health_scan: "logSystem",
  cmd_is_admin: "logAdmin", cmd_broker_status: "logBroker", cmd_hw_profile: "dashHardwareProfile",
  cmd_list_tweaks: "logSettings", cmd_apply_tweak: "logApply", cmd_revert_tweak: "logRevert",
  cmd_optimize_apply: "navAutoOpt", cmd_gpu_scan: "navGpuTweaks", cmd_privacy_scan: "navPrivacy",
  cmd_debloater_tweaks_list: "navDebloater", cmd_services_list: "navServices",
  cmd_startup_list: "navStartup", cmd_schedtasks_list: "navSchedTasks", cmd_proc_list: "navProcesses",
  cmd_powerplan_list: "navPowerPlan", cmd_boot_scan: "navBootOpt", cmd_run_benchmark: "navBenchmark",
  cmd_recovery_timeline: "recoveryTitle", cmd_guard_scan: "navSecRecovery",
  cmd_scan_cleanup: "navCleanup", cmd_security_scan: "navSecurity", cmd_hw_full: "navHwMonitor",
  cmd_drivers_list: "navDrivers", cmd_nv_status: "navNvControl", cmd_game_list: "navGameProfiles",
  cmd_bench_history: "navBenchmark", cmd_profile_list: "navProfiles", cmd_hwcheck: "navDeepCheck",
  cmd_scan_app_updates: "navUpdates", cmd_scan_driver_updates: "navDrivers",
  cmd_run_cleanup: "navCleanup", cmd_list_restore_points: "navRestorePoints",
};

const failed = (status: ActivityStatus) => ["failed", "rejected", "reportedIssues"].includes(status);

export function ActivityLog() {
  const { t, lang } = useLang();
  const entries = useSyncExternalStore(activityLog.subscribe, activityLog.getSnapshot);
  const [open, setOpen] = useState(false);
  const [technical, setTechnical] = useState(false);
  const [configuring, setConfiguring] = useState(false);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("all");
  const toggleRef = useRef<HTMLButtonElement>(null);

  // Capture survives hiding the panel. Only one snapshot request can be active.
  useEffect(() => {
    if (!technical) return;
    let disposed = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const snapshot = await api.activitySnapshot();
        if (!disposed) {
          mergeProcesses(snapshot);
          setError(snapshot.helperError ?? "");
        }
      } catch (error) {
        if (!disposed) setError(String(error));
      } finally {
        if (!disposed) timer = setTimeout(poll, 1000);
      }
    };
    void poll();
    return () => { disposed = true; clearTimeout(timer); };
  }, [technical]);

  const configure = async () => {
    setConfiguring(true); setError("");
    try {
      await api.activityConfigure(!technical);
      if (technical) activityLog.clearProcesses();
      setTechnical(!technical);
    } catch (error) { setError(String(error)); }
    finally { setConfiguring(false); }
  };
  const close = () => { setOpen(false); toggleRef.current?.focus(); };
  const displayName = (command: string) => {
    const key = commandLabels[command];
    return key ? t(key) : command;
  };
  const visible = entries.filter(entry => {
    if (filter === "app" && entry.source !== "app") return false;
    if (filter === "process" && entry.source === "app") return false;
    if (filter === "errors" && !failed(entry.status)) return false;
    return `${entry.source === "app" ? displayName(entry.command) : ""} ${entry.command} ${entry.details ?? ""} ${entry.error ?? ""}`.toLowerCase().includes(query.toLowerCase());
  }).slice().reverse();
  const pending = entries.filter(entry => ["pending", "starting", "running"].includes(entry.status)).length;

  return <>
    <button ref={toggleRef} className={`btn small ghost ${open ? "activity-toggle-on" : ""}`}
      aria-expanded={open} aria-controls="activity-panel" onClick={() => setOpen(!open)}>
      <span aria-hidden="true">≡</span> {t("activityTitle")}{pending > 0 && <span className="activity-count">{pending}</span>}
    </button>
    {open && <section id="activity-panel" className="activity-panel" aria-label={t("activityTitle")}
      onKeyDown={event => { if (event.key === "Escape") { event.stopPropagation(); close(); } }}>
      <div className="activity-heading"><b>{t("activityTitle")}</b>
        <span className="muted">{entries.length}/200</span>
        <button className="btn small ghost" onClick={close} aria-label={t("close")}>×</button>
      </div>
      <p className="muted activity-note">{t("activityScope")}</p>
      <label className="activity-technical"><input type="checkbox" checked={technical} disabled={configuring} onChange={() => void configure()} />{t("activityTechnical")}</label>
      {technical && <p className="muted activity-note">{t("activityTechnicalScope")}</p>}
      <div className="activity-toolbar">
        <input aria-label={t("activitySearch")} placeholder={t("activitySearch")} value={query} onChange={e => setQuery(e.target.value)} />
        <select aria-label={t("activityFilter")} value={filter} onChange={e => setFilter(e.target.value)}>
          {["all", "app", "process", "errors"].map(value => <option key={value} value={value}>{t(`activityFilter_${value}` as TKey)}</option>)}
        </select>
        <button className="btn small ghost" onClick={activityLog.clear}>{t("activityClear")}</button>
      </div>
      {error && <p role="alert" className="diag-error">{error}</p>}
      <div className="activity-entries">
        {visible.length === 0 && <p className="muted">{t("activityEmpty")}</p>}
        {visible.map(entry => <details key={entry.id} className={`activity-entry ${failed(entry.status) ? "has-error" : ""}`}>
          <summary>
            <time dateTime={new Date(entry.startedAt).toISOString()}>{new Date(entry.startedAt).toLocaleTimeString(lang)}</time>
            <span className="activity-command">{entry.source === "app" ? displayName(entry.command) : entry.command.split("\n")[0]}</span>
            <span className={`activity-status ${failed(entry.status) ? "is-error" : ""}`}>{t(`activityStatus_${entry.status}` as TKey)}</span>
          </summary>
          <div className="activity-meta">{t(`activitySource_${entry.source}` as TKey)}
            {entry.durationMs != null && <> · {entry.durationMs} ms</>}
            {entry.pid != null && <> · PID {entry.pid}</>}
            {entry.exitCode != null && <> · Exit {entry.exitCode}</>}
          </div>
          <pre>{entry.command}{entry.details ? `\n${entry.details}` : ""}</pre>
          {entry.error && <pre className="diag-error">{entry.error}</pre>}
        </details>)}
      </div>
    </section>}
  </>;
}
