import React, { useEffect, useState } from "react";
import { api } from "../../api";
import { useLang } from "../../i18n";
import type { OverlaySample, GameWindow } from "../../lib/gameDiagnostics";
import { ActionBtn, ErrorBanner } from "../ui";
import { GameDiagnosticPanel } from "./GameDiagnosticPanel";

type Observation = { time: string; dll: string; loaded: boolean };
export function OverlayCard() {
  const { t } = useLang();
  const [windows, setWindows] = useState<GameWindow[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [selected, setSelected] = useState("");
  const [watch, setWatch] = useState(false);
  const [sample, setSample] = useState<OverlaySample | null>(null);
  const [history, setHistory] = useState<Observation[]>([]);
  const [lastMode, setLastMode] = useState<{ on: boolean; time: string } | null>(null);
  const [error, setError] = useState("");
  const key = (w: GameWindow) => `${w.pid}:${w.started}`;
  const target = windows.find(w => key(w) === selected);
  function reset() {
    setWatch(false); setSample(null); setHistory([]); setLastMode(null); setError("");
  }
  async function load() {
    reset();
    setWindows([]); setSelected(""); setLoaded(false);
    const result = await api.gameWindows();
    setWindows(result.windows);
    setLoaded(true);
    setSelected(result.windows[0] ? key(result.windows[0]) : "");
  }
  useEffect(() => {
    if (!watch || !target) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    let previous = new Set<string>();
    async function poll(w: GameWindow) {
      try {
        const next = await api.inspectGame(w.pid, w.started);
        if (!active) return;
        const time = new Date().toLocaleTimeString();
        setSample(next);
        if (next.gameMode !== null) setLastMode({ on: next.gameMode, time });
        if (!next.moduleError) {
          const current = new Set(Object.keys(next.overlays));
          const changes = [
            ...[...current].filter(dll => !previous.has(dll)).map(dll => ({ time, dll, loaded: true })),
            ...[...previous].filter(dll => !current.has(dll)).map(dll => ({ time, dll, loaded: false })),
          ];
          if (changes.length) setHistory(old => [...changes, ...old].slice(0, 100));
          previous = current;
        }
        timer = setTimeout(() => void poll(w), 3000);
      } catch (e) {
        if (active) { setError(String(e)); setWatch(false); }
      }
    }
    void poll(target);
    return () => { active = false; clearTimeout(timer); };
  }, [watch, target]);

  return <GameDiagnosticPanel icon="overlay" title={t("inspectorTitle")} description={t("inspectorHint")}
    action={<ActionBtn className="btn small ghost" label={t("gameModeSettings")} onRun={() => api.openWindowsSettings("gaming-gamemode")} />}>
    <div className="gd-section gd-toolbar">
      <label className="gd-field"><span>{t("diagTargetWindow")}</span>
        <select disabled={watch || !windows.length} value={selected} onChange={e => { reset(); setSelected(e.target.value); }}>
          {!windows.length && <option value="">{t(loaded ? "diagNoWindows" : "diagWindowPlaceholder")}</option>}
          {windows.map(w => <option key={key(w)} value={key(w)}>{w.name} ({w.pid})</option>)}
        </select>
      </label>
      <ActionBtn className={target ? "btn ghost" : "btn"} label={t("inspectorWindows")} onRun={load} disabled={watch} />
      <button className={target && !watch ? "btn" : "btn ghost"} disabled={!target} onClick={() => { if (!watch) reset(); setWatch(!watch); }}>
        {t(watch ? "inspectorStop" : "inspectorStart")}
      </button>
    </div>
    <ErrorBanner msg={error} />
    {watch && !sample && <p className="gd-empty" role="status">{t("loading")}</p>}
    {sample && <>
      <dl className="gd-metrics">
        <div><dt>{t("inspectorList")}</dt><dd>{sample.listed === null ? t("unknown") : t(sample.listed ? "diagYes" : "diagNo")}</dd></div>
        <div><dt>{t("inspectorPower")}</dt><dd>{lastMode ? <>{t(lastMode.on ? "diagYes" : "diagNo")} <small className="gd-meta">{lastMode.time}</small></> : t("unknown")}</dd></div>
      </dl>
      <ErrorBanner msg={sample.listError} />
      <div className="gd-section">
        <h3>{t("diagLoadedOverlays")}</h3>
        <ErrorBanner msg={sample.moduleError} />
        {!sample.moduleError && (Object.keys(sample.overlays).length ? <ul className="gd-list">
          {Object.entries(sample.overlays).map(([dll, vendor]) => <li className="gd-line" key={dll}><strong>{vendor}</strong><code className="gd-meta">{dll}</code></li>)}
        </ul> : <p className="gd-note">{t("inspectorEmpty")}</p>)}
        {history.length > 0 && <details className="gd-disclosure"><summary><span className="gd-copy">{t("inspectorHistory")}</span><span className="gd-count">{history.length}</span></summary>
          <ul className="gd-list gd-detail">{history.map((item, i) => <li className="gd-line" key={i}>
            <time className="gd-meta">{item.time}</time><code className="gd-copy">{item.dll}</code><span>{t(item.loaded ? "diagLoaded" : "diagUnloaded")}</span>
          </li>)}</ul>
        </details>}
      </div>
    </>}
  </GameDiagnosticPanel>;
}
