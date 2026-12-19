import React, { useState } from "react";
import { api } from "../../api";
import { useLang, type TKey } from "../../i18n";
import { groupCrashes, type CrashReport, type ModLog, type LibraryGame, type RgbConfig, type VulkanLayer, type LayerOption } from "../../lib/gameDiagnostics";
import { ActionBtn, ErrorBanner } from "../ui";
import { GameDiagnosticPanel } from "./GameDiagnosticPanel";

const layerNames: Record<string, string> = {steam_vulkan_overlay_off: "Steam Vulkan Overlay", steam_fossilize_off: "Steam Fossilize", obs_vulkan_capture_off: "OBS Vulkan Capture"};

function LayerInventory({ layers }: { layers: VulkanLayer[] }) {
  const { t } = useLang();
  const groups = new Map<string, { name: string; entries: VulkanLayer[] }>();
  const source = (scope: string) => scope === "HKCU" ? t("diagAccount") : scope === "HKLM" ? t("diagSystem") : scope;
  const view = (v: string) => v === "Registry64" ? "64 Bit" : v === "Registry32" ? "32 Bit" : v;
  for (const layer of layers) {
    const file = layer.manifest.split(/[\\/]/).pop() || layer.manifest;
    let name: string | undefined;
    if (/^steamoverlayvulkanlayer(?:64)?\.json$/i.test(file)) name = "Steam Overlay";
    if (/^steamfossilizevulkanlayer(?:64)?\.json$/i.test(file)) name = "Steam Fossilize";
    if (/^medal-vulkan(?:32|64)-v\d+\.json$/i.test(file)) name = "Medal";
    const key = name ?? layer.manifest.toLowerCase();
    const group = groups.get(key);
    if (group) group.entries.push(layer);
    else groups.set(key, { name: name ?? file, entries: [layer] });
  }
  return <section className="gd-pane">
    <h3>{t("diagRegisteredLayers")} <span className="gd-count">{layers.length}</span></h3>
    {!layers.length && <p className="gd-note">{t("diagNoEntries")}</p>}
    <div className="gd-list">{[...groups].map(([key, { name, entries }]) => {
      const state = entries[0].enabled;
      const mixed = entries.some(e => e.enabled !== state);
      const status = (s: boolean | null) => t(s === null ? "unknown" : s ? "diagRegOn" : "diagRegOff");
      const scopes = [...new Set(entries.map(e => source(e.scope)))].join(", ");
      const views = [...new Set(entries.map(e => view(e.view)))].sort().join(" / ");
      return <details className="gd-disclosure" key={key}>
        <summary><span className="gd-copy"><strong>{name}</strong><span className="gd-meta">{scopes} · {views}</span></span>
          <span className={`gd-status${!mixed && state ? " is-active" : ""}`}>{mixed ? t("diagMixed") : status(state)}</span>
        </summary>
        <div className="gd-detail">{entries.map(e => <div className="gd-record" key={`${e.scope}:${e.view}:${e.manifest}`}>
          <strong>{source(e.scope)} · {view(e.view)} · {status(e.enabled)}</strong>
          <code>{e.manifest}</code>
        </div>)}</div>
      </details>;
    })}</div>
  </section>;
}

function VulkanCard() {
  const { t } = useLang();
  const [data, setData] = useState<{ layers: VulkanLayer[]; options: LayerOption[] } | null>(null);
  const load = async () => { setData(await api.vulkanLayers()); };
  const [steamGames, setSteamGames] = useState<LibraryGame[] | null>(null);
  const [appId, setAppId] = useState(0);
  return <GameDiagnosticPanel icon="layers" title={t("vulkanDiagTitle")} description={t("vulkanDiagHint")}
    action={<ActionBtn className="btn small ghost" label={t("diagScanLayers")} onRun={load} />}>
    {data && <div className="gd-panels"><LayerInventory layers={data.layers} />
      <section className="gd-pane"><h3>{t("diagLayerControls")}</h3>
      <div className="gd-list">{data.options.map(o => {
        const label = layerNames[o.id] ?? o.id;
        const action = t(o.undoable ? "revert" : "vulkanDisable");
        return <div key={o.id} className="gd-line"><span className="gd-copy"><strong>{label}</strong>
          <span className="gd-meta">{t(o.status === "applied" ? "diagOptOut" : o.status === "not_applied" ? "diagNoOptOut" : "unknown")}</span></span>
          <ActionBtn className="btn small ghost" label={action} disabled={!o.undoable && o.status === "applied"} onRun={async () => {
            if (!window.confirm(`${action}: ${label}?\n${t("vulkanScope")}`)) return;
            if (o.undoable) await api.revertTweak(o.id); else await api.applyTweak(o.id);
            await load();
          }} /></div>;
      })}</div>
      <p className="gd-note">{t("vulkanScope")}</p></section>
    </div>}
    <section className="gd-section"><h3>{t("diagSteamGame")}</h3>
    <p className="gd-note">{t("steamPerGameHint")}</p>
    <div className="gd-toolbar">
    {!!steamGames?.length && <label className="gd-field"><span>{t("diagSteamTitle")}</span><select value={appId} onChange={e => setAppId(Number(e.target.value))}>
      {steamGames.map((g, i) => <option key={i} value={g.steamAppId!}>{g.name}</option>)}
    </select></label>}
    <ActionBtn className="btn small ghost" label={t("diagLibrary")} onRun={async () => {
      const inventory = await api.gameStorageCheck();
      if (inventory.error) throw new Error(inventory.error);
      const games: LibraryGame[] = inventory.games.filter((g: LibraryGame) => g.steamAppId);
      setSteamGames(games); setAppId(games[0]?.steamAppId ?? 0);
    }} />
    {!!steamGames?.length && <ActionBtn className="btn small ghost" label={t("steamProperties")} onRun={() => api.steamProperties(appId)} />}
    </div>
    {steamGames?.length === 0 && <p className="gd-empty">{t("diagNoSteam")}</p>}
    </section>
  </GameDiagnosticPanel>;
}

function RgbCard() {
  const { t } = useLang();
  const [config, setConfig] = useState<RgbConfig | null>(null);
  const [profile, setProfile] = useState("");
  const load = async () => {
    const next = await api.rgbStatus();
    setConfig(next); setProfile(next.profiles[0] ?? "");
  };
  return <GameDiagnosticPanel icon="rgb" title={t("rgbDiagTitle")} description={t("rgbHint")}
    action={<ActionBtn className="btn small ghost" label={t("diagFindProfiles")} onRun={load} />}>
    {config && <div className="gd-section">
      {config.command && <details className="gd-disclosure"><summary><span className="gd-copy">{t("diagLoginCommand")}</span></summary><div className="gd-detail"><code>{config.command}</code></div></details>}
      {!config.installed ? <p className="gd-note">{t("rgbMissing")}</p> : !config.profiles.length && <p className="gd-note">{t("rgbNoProfiles")}</p>}
      <div className="gd-toolbar">
      {config.installed && config.profiles.length > 0 && <label className="gd-field"><span>{t("diagLightingProfile")}</span><select value={profile} onChange={e => setProfile(e.target.value)}>
          {config.profiles.map(p => <option key={p}>{p}</option>)}
        </select></label>}
      {(config.entryId || (config.installed && profile)) && <ActionBtn className="btn small ghost" label={t(config.entryId ? "revert" : "apply")} disabled={!config.entryId && !!config.command} onRun={async () => {
        if (!window.confirm(config.entryId ? t("rgbRemove") : `${t("rgbDiagTitle")}: ${profile}?`)) return;
        if (config.entryId) await api.revertEntry(config.entryId); else await api.rgbEnable(profile);
        await load();
      }} />}
      </div>
    </div>}
  </GameDiagnosticPanel>;
}

function ModLogs() {
  const { t } = useLang();
  const [games, setGames] = useState<LibraryGame[] | null>(null);
  const [path, setPath] = useState("");
  const [logs, setLogs] = useState<ModLog[] | null>(null);
  const [busy, setBusy] = useState(false);
  return <section className="gd-section"><h3>{t("diagModLogs")}</h3>
    <p className="gd-note">{t("modLogHint")}</p>
    <div className="gd-toolbar">
    {games && games.length > 0 && <label className="gd-field"><span>{t("diagGame")}</span><select value={path} disabled={busy} onChange={e => { setPath(e.target.value); setLogs(null); }}>
      {games.map((g, i) => <option value={g.path} key={i}>{g.launcher}: {g.name}</option>)}
    </select></label>}
    <ActionBtn className="btn small ghost" label={t("diagLibrary")} disabled={busy} onRun={async () => {
      setLogs(null); setGames(null); setPath("");
      const inventory = await api.gameStorageCheck();
      if (inventory.error) throw new Error(inventory.error);
      setGames(inventory.games); setPath(inventory.games[0]?.path ?? "");
    }} />
    {games && games.length > 0 && <ActionBtn label={t("diagRead")} onRun={async () => {
      setBusy(true); setLogs(null);
      try { setLogs((await api.gameModLogs(path)).logs); } finally { setBusy(false); }
    }} />}
    </div>
    {games?.length === 0 && <p className="gd-empty">{t("stoNoGames")}</p>}
    {logs && (logs.length ? <ul className="gd-list">{logs.map(l => <li className="gd-line" key={l.name}>
      <span className="gd-copy"><strong>{l.name}</strong><span className="gd-meta">{l.modified && new Date(l.modified).toLocaleString()}</span></span>
      <span>{t("diagWarnings")}: {l.warnings} · {t("error")}: {l.errors}</span>
    </li>)}</ul> : <p className="gd-empty">{t("diagNoEntries")}</p>)}
  </section>;
}

function CrashCard() {
  const { t } = useLang();
  const [result, setResult] = useState<CrashReport | null>(null);
  const explanations: Record<string, TKey> = {
    appCrash: "diagAppCrash", hang: "diagHang", hardware: "diagHardware", power: "diagPower",
    gpuReset: "diagGpuReset", bugcheck: "diagBugcheck", liveKernel: "diagLiveKernel",
  };
  return <GameDiagnosticPanel icon="crash" title={t("crashDiagTitle")} description={t("crashDiagHint")}
    action={<ActionBtn className="btn small ghost" label={t("diagScanEvents")} onRun={async () => { setResult(null); setResult(await api.gameCrashes()); }} />}>
    {result && <div className="gd-section">
      {result.errors.map(e => <ErrorBanner key={e} msg={e} />)}
      <ErrorBanner msg={result.dumpError} />
      {!!result.dumps?.length && <><h3>Minidumps</h3><div className="gd-list">{result.dumps.map(d => <div key={d.name}>
        <div className="gd-line"><strong>{d.name}</strong><code>{d.code ?? d.error ?? t("unknown")}</code></div>
        {!!d.drivers?.length && <details className="gd-disclosure"><summary><span className="gd-copy">{t("dumpDriverNames")}</span></summary><p className="gd-detail">{d.drivers.join(", ")}</p></details>}
      </div>)}</div></>}
      <h3>{t("diagWindowsEvents")} <span className="gd-count">{result.events.length}</span></h3>
      {!result.events.length && <p className="gd-note">{t("diagNoEntries")}</p>}
      <div className="gd-list">{groupCrashes(result.events).map(({ event, count }, i) => <details className="gd-disclosure" key={i}>
        <summary><span className="gd-copy"><strong>{event.app ?? event.provider}</strong>
          <span className="gd-meta">{new Date(event.time).toLocaleString()} · ID {event.id} {event.module} {event.code}</span></span>
          <span className="gd-count">×{count}</span></summary>
        <div className="gd-detail">{explanations[event.kind] && <p>{t(explanations[event.kind])}</p>}
        <p>{event.detail}</p>
        </div>
      </details>)}</div>
    </div>}
    <ModLogs />
  </GameDiagnosticPanel>;
}

function DefenderGameCard() {
  const { t } = useLang();
  const [games, setGames] = useState<(LibraryGame & { covered: boolean })[] | null>(null);
  return <GameDiagnosticPanel icon="defender" title={t("defenderGameTitle")} description={t("defenderGameHint")}
    action={<ActionBtn className="btn small ghost" label={t("diagCompare")} onRun={async () => { setGames(null); setGames((await api.defenderGames()).games); }} />}>
    {games && <div className="gd-section"><h3>{t("diagGames")} <span className="gd-count">{games.length}</span></h3>
      {games.length ? <div className="gd-list">{games.map((g, i) => <details className="gd-disclosure" key={i}>
        <summary><span className="gd-copy"><strong>{g.name}</strong><span className="gd-meta">{g.launcher}</span></span>
          <span className={`gd-status${g.covered ? " is-warning" : ""}`}>{t(g.covered ? "defenderCovered" : "defenderNoMatch")}</span></summary>
        <div className="gd-detail"><code>{g.path}</code></div>
      </details>)}</div> : <p className="gd-note">{t("stoNoGames")}</p>}
    </div>}
    <div className="gd-section"><ActionBtn className="btn small ghost" label={t("defenderSettings")} onRun={() => api.openWindowsSettings("defender-protection")} /></div>
  </GameDiagnosticPanel>;
}

export function IntegrationCards() {
  return <>
    <div className="mt"><VulkanCard /></div>
    <div className="mt"><CrashCard /></div>
    <div className="mt"><RgbCard /></div>
    <div className="mt"><DefenderGameCard /></div>
  </>;
}
