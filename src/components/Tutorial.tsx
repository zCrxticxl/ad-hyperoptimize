import React, { useEffect, useRef, useState } from "react";
import type { Mode } from "../App";
import { TKey, useLang } from "../i18n";
import "./tutorial.css";

type Step = {
  id: string;
  title: TKey;
  body: TKey;
  links: { tool: string; label: TKey; expert?: boolean }[];
};

export const tutorialSteps: Step[] = [
  { id: "expert", title: "tutorial_expert_title", body: "tutorial_expert_body", links: [] },
  { id: "scan", title: "tutorial_scan_title", body: "tutorial_scan_body", links: [
    { tool: "systemcheck", label: "navSystemCheck" }, { tool: "benchmark", label: "navBenchmark" },
  ] },
  { id: "recovery", title: "tutorial_recovery_title", body: "tutorial_recovery_body", links: [
    { tool: "restorepoints", label: "navRestorePoints" }, { tool: "reports", label: "recoveryTitle" },
  ] },
  { id: "optimize", title: "tutorial_optimize_title", body: "tutorial_optimize_body", links: [
    { tool: "autoopt", label: "navAutoOpt" }, { tool: "optimize", label: "navOptimize" },
  ] },
  { id: "power", title: "tutorial_power_title", body: "tutorial_power_body", links: [
    { tool: "powerplan", label: "navPowerPlan" },
  ] },
  { id: "gpu", title: "tutorial_gpu_title", body: "tutorial_gpu_body", links: [
    { tool: "gputweaks", label: "navGpuTweaks" },
  ] },
  { id: "timer", title: "tutorial_timer_title", body: "tutorial_timer_body", links: [
    { tool: "perftweaks", label: "navPerfTweaks", expert: true },
  ] },
  { id: "debloat", title: "tutorial_debloat_title", body: "tutorial_debloat_body", links: [
    { tool: "debloater", label: "navDebloater" },
  ] },
  { id: "startup", title: "tutorial_startup_title", body: "tutorial_startup_body", links: [
    { tool: "startup", label: "navStartup" },
  ] },
  { id: "services", title: "tutorial_services_title", body: "tutorial_services_body", links: [
    { tool: "services", label: "navServices" },
  ] },
  { id: "privacy", title: "tutorial_privacy_title", body: "tutorial_privacy_body", links: [
    { tool: "privacy", label: "navPrivacy" }, { tool: "security", label: "navSecurity" },
  ] },
  { id: "updates", title: "tutorial_updates_title", body: "tutorial_updates_body", links: [
    { tool: "updates", label: "navUpdates" }, { tool: "drivers", label: "navDrivers", expert: true },
  ] },
  { id: "verify", title: "tutorial_verify_title", body: "tutorial_verify_body", links: [
    { tool: "systemcheck", label: "navSystemCheck" }, { tool: "benchmark", label: "navBenchmark" },
    { tool: "reports", label: "recoveryTitle" },
  ] },
];

const STORAGE_KEY = "ui.tutorial.v1";
type Status = "done" | "skipped";
type Progress = { current: string; statuses: Record<string, Status> };
const emptyProgress = (): Progress => ({ current: tutorialSteps[0].id, statuses: {} });

function loadProgress(): Progress & { storageError: boolean } {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...emptyProgress(), storageError: false };
    const saved = JSON.parse(raw);
    const progress = emptyProgress();
    if (tutorialSteps.some(step => step.id === saved?.current)) progress.current = saved.current;
    for (const step of tutorialSteps) {
      const status = saved?.statuses?.[step.id];
      if (status === "done" || status === "skipped") progress.statuses[step.id] = status;
    }
    return { ...progress, storageError: false };
  } catch (error) {
    console.error("Could not load tutorial progress", error);
    return { ...emptyProgress(), storageError: true };
  }
}

export function Tutorial({ open, onClose, mode, setMode, go, busy }: {
  open: boolean; onClose: () => void; mode: Mode; setMode: (mode: Mode) => void;
  go: (tool: string) => void; busy: boolean;
}) {
  const { t } = useLang();
  const [progress, setProgress] = useState(loadProgress);
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    if (open) panel.current?.scrollIntoView({ block: "start" });
  }, [open]);
  const save = (next: Progress) => {
    let storageError = false;
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(next)); }
    catch (error) {
      console.error("Could not save tutorial progress", error);
      storageError = true;
    }
    setProgress({ ...next, storageError });
  };
  const index = tutorialSteps.findIndex(step => step.id === progress.current);
  const step = tutorialSteps[index];
  const done = Object.values(progress.statuses).filter(status => status === "done").length;
  const skipped = Object.values(progress.statuses).filter(status => status === "skipped").length;
  const select = (current: string) => save({ current, statuses: progress.statuses });
  const mark = (status: Status) => {
    save({
      current: tutorialSteps[Math.min(index + 1, tutorialSteps.length - 1)].id,
      statuses: { ...progress.statuses, [step.id]: status },
    });
    if (status === "done" && index === tutorialSteps.length - 1) onClose();
  };

  if (!open) return null;
  return <section ref={panel} id="tutorial-panel" className="tutorial-panel" aria-labelledby="tutorial-heading">
    <div className="tutorial-heading">
      <h2 id="tutorial-heading">{t("tutorialTitle")}</h2>
      <button className="btn small ghost" onClick={onClose}>{t("tutorialClose")}</button>
    </div>
    <p className="muted">{t("tutorialIntro")}</p>
    {progress.storageError && <p role="alert">{t("tutorialStorageError")}</p>}
    <div className="tutorial-progress">
      <progress value={done + skipped} max={tutorialSteps.length} aria-label={t("tutorialTitle")} />
      <span>{t("tutorialProgress").replace("{done}", String(done)).replace("{skipped}", String(skipped)).replace("{total}", String(tutorialSteps.length))}</span>
    </div>
    {done + skipped === tutorialSteps.length && <p role="status">{t("tutorialComplete")}</p>}
    <label className="tutorial-choose">
      <span className="muted">{t("tutorialChoose")}</span>
      <select value={step.id} onChange={event => select(event.target.value)}>
        {tutorialSteps.map((item, i) => <option key={item.id} value={item.id}>
          {i + 1}. {t(item.title)} · {t(`tutorial_status_${progress.statuses[item.id] ?? "open"}` as TKey)}
        </option>)}
      </select>
    </label>
    <h3>{index + 1}. {t(step.title)}</h3>
    <p>{t(step.body)}</p>
    <div className="tutorial-actions">
      {(step.id === "expert" || (mode !== "expert" && step.links.some(link => link.expert))) &&
        <button className="btn small" disabled={busy || mode === "expert"} onClick={() => setMode("expert")}>
          {t("modeSwitchExpert")}{mode === "expert" ? " ✓" : ""}
        </button>}
      {step.links.map(link => <button key={link.tool} className="btn small" disabled={busy || (!!link.expert && mode !== "expert")}
        onClick={() => go(link.tool)}>{t(link.label)} →</button>)}
    </div>
    {mode !== "expert" && step.links.some(link => link.expert) && <p className="muted">{t("tutorialExpertRequired")}</p>}
    {busy && <p role="status" className="muted">{t("tutorialPending")}</p>}
    <div className="tutorial-actions tutorial-footer">
      <button className="btn small ghost" disabled={index === 0} onClick={() => select(tutorialSteps[index - 1].id)}>{t("tutorialBack")}</button>
      <button className="btn small ghost" disabled={index === tutorialSteps.length - 1} onClick={() => select(tutorialSteps[index + 1].id)}>{t("tutorialNext")}</button>
      <button className="btn small" onClick={() => mark("done")}>{t("tutorialDone")}</button>
      <button className="btn small ghost" onClick={() => mark("skipped")}>{t("tutorialSkip")}</button>
      <button className="btn small ghost tutorial-reset" title={t("tutorialResetHint")} onClick={() => save(emptyProgress())}>{t("tutorialReset")}</button>
    </div>
  </section>;
}
