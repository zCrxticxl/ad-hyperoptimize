import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { Card, ScrollTable, ErrorBanner, Spinner, Stat } from "../components/ui";
import { closeGroups, ProcessLevels, StillOpen } from "../components/ProcessLevels";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";
import { levelText } from "../lib/processLevelText";
import { groupId, groupProcesses, type Category, type Group, type LevelScan, type Proc } from "../lib/processLevels";

const PRIORITIES = ["Idle", "BelowNormal", "Normal", "AboveNormal", "High", "RealTime"];
const PERM_PRIORITIES = ["Idle", "BelowNormal", "Normal", "AboveNormal", "High"];
const INTERVALS = [
  { v: 0, label: "" },
  { v: 1000, label: "1s" },
  { v: 2000, label: "2s" },
  { v: 3000, label: "3s" },
  { v: 5000, label: "5s" },
  { v: 10000, label: "10s" },
];

// BigInt: JS bitwise ops are 32-bit, so `1 << c` wrapped on systems with
// more than 32 cores and produced silently wrong affinity masks.
function parseCores(s: string, max: number): bigint {
  let mask = 0n;
  for (const part of s.split(",").map((x) => x.trim()).filter(Boolean)) {
    const m = part.match(/^(\d+)\s*-\s*(\d+)$/);
    if (m) {
      for (let c = +m[1]; c <= +m[2] && c < max; c++) mask |= 1n << BigInt(c);
    } else if (/^\d+$/.test(part) && +part < max) {
      mask |= 1n << BigInt(+part);
    }
  }
  return mask;
}

export default function Processes({ admin = false, mode = "expert", requestExpert }: {
  admin?: boolean; mode?: "beginner" | "expert"; requestExpert?: (label: string) => boolean;
}) {
  const { t, lang } = useLang();
  const { x } = levelText(lang);
  const [data, setData] = useState<{ coreCount: number; processes: Proc[] } | null>(null);
  const [scan, setScan] = useState<LevelScan | null>(null);
  const [scanning, setScanning] = useState(false);
  const [perm, setPerm] = useState<Record<string, string>>({});
  const [filter, setFilter] = useState("");
  const [category, setCategory] = useState<Category | "all">("all");
  const [sortKey, setSortKey] = useState<"cpu" | "memMb" | "count">("memMb");
  const [interval, setIntervalMs] = useState(0);
  const [msg, setMsg] = useState("");
  const [loadError, setLoadError] = useState("");
  const [busy, setBusy] = useState("");
  const [confirming, setConfirming] = useState<Group | null>(null);
  const [opened, setOpened] = useState<Set<string>>(new Set());
  const [stillOpen, setStillOpen] = useState<Group[]>([]);
  const [expand, setExpand] = useState<{ pid: number; kind: "affinity" | "perm" } | null>(null);
  const [affinityText, setAffinityText] = useState("");
  const [permPrio, setPermPrio] = useState("High");
  const revision = useRef(0);

  const load = () => api.procList().then((d) => { setData(d); setLoadError(d.serviceError ? t("procServicesUnavailable") + " " + d.serviceError : ""); }).catch((e) => setLoadError(engineText(String(e), lang)));
  const loadPerm = () => api.permPriorityList().then(setPerm).catch(() => {});
  const loadScan = async () => {
    const own = ++revision.current;
    setScanning(true);
    let next: LevelScan | null = null;
    let error = "";
    try { next = await api.procLevelScan(); } catch (e) { error = String(e); }
    if (own !== revision.current) return;
    setScan((old) => next?.now && next.entries ? next : {
      now: old?.now ?? { processes: 0, usedMb: 0, time: 0 }, entries: old?.entries ?? [], starters: old?.starters ?? [],
      revision: null, active: old?.active ?? { level: null, keys: [] }, error: next?.error || error || "no data",
    });
    setScanning(false);
  };
  const reload = async () => { await Promise.all([load(), loadScan()]); };

  // The list appears first; the slower check of services and tasks follows.
  useEffect(() => { void load(); void loadPerm(); void loadScan(); return () => { revision.current++; }; }, []);
  useEffect(() => {
    if (interval <= 0) return;
    const timer = window.setInterval(load, interval);
    return () => window.clearInterval(timer);
  }, [interval]);

  const groups = useMemo(() => groupProcesses(data?.processes ?? []), [data]);
  const q = filter.trim().toLowerCase();
  const shown = groups
    .filter((g) => (category === "all" || g.category === category) && (!q || g.procs.some((p) => p.name.toLowerCase().includes(q))))
    .sort((a, b) => (sortKey === "count" ? b.procs.length - a.procs.length : b[sortKey] - a[sortKey]));
  const names: Record<Category, string> = { program: x("catProgram"), service: x("catService"), driver: x("catDriver"), windows: x("catWindows") };
  const kinds = { startup: x("kindStartup"), task: x("kindTask"), service: x("kindService") };
  const active = new Set(scan?.active.keys ?? []);

  const act = async (key: string, fn: () => Promise<unknown>, ok = "") => {
    setMsg(""); setBusy(key);
    try {
      await fn();
      if (ok) setMsg(ok);
      void loadPerm();
    } catch (e) {
      setMsg(engineText(String(e), lang));
    } finally {
      await load();
      setBusy("");
    }
  };
  const end = (g: Group) => act(g.key, async () => {
    setConfirming(null); setStillOpen([]);
    const r = await closeGroups([g]);
    setStillOpen(r.stillOpen);
    if (r.failed.length) throw r.failed.map((f) => `${f.name ?? f.pid}: ${engineText(f.error ?? "", lang)}`).join("\n");
    if (!r.stillOpen.length) setMsg(`✔ ${g.label}: ${x("stClosed")}`);
  });
  const starts = async (run: () => Promise<{ results: { status: string; error?: string }[] }>) => {
    const failed = (await run()).results.filter((r) => r.status === "failed");
    await loadScan();
    if (failed.length) throw failed.map((r) => engineText(r.error ?? "", lang)).join("\n");
  };

  const controls = (p: Proc) => {
    const permFor = perm[p.name?.toLowerCase?.() ?? ""];
    return (
      <React.Fragment key={p.pid}>
        <tr style={{ background: "var(--bg2)" }}>
          <td style={{ paddingLeft: 28 }} title={p.path}>
            {p.name} <span className="muted" style={{ fontSize: 11 }}>PID {p.pid}</span>
            {p.protected && <span className="muted" style={{ fontSize: 10 }}> 🔒 {t("procProtected")}</span>}
            {permFor && <span style={{ color: "var(--cyan)", fontSize: 10 }}> ★ {t("procPerm")} {permFor}</span>}
          </td>
          <td />
          <td style={{ color: p.cpu > 20 ? "var(--orange)" : undefined }}>{p.own ? "—" : p.cpu}</td>
          <td className="muted">{p.memMb} MB</td>
          <td colSpan={2}>
            <div className="row" style={{ gap: 4 }}>
              <select
                className="select"
                defaultValue=""
                disabled={!p.started}
                aria-label={`${t("procPriority")} ${p.name}`}
                style={{ padding: "3px 6px", fontSize: 11 }}
                onChange={(e) => {
                  const v = e.target.value;
                  e.target.value = "";
                  if (!v) return;
                  if (v === "RealTime" && !window.confirm(t("procRealTimeWarn"))) return;
                  void act("", () => api.procPriority(p.pid, p.started!, v), `✔ ${p.name} → ${v} (${t("procUntilRestart")})`);
                }}
              >
                <option value="">{t("procPriority")}: {t("procNow")}</option>
                {PRIORITIES.map((pr) => <option key={pr} value={pr}>{pr}</option>)}
              </select>
              <button className="btn small ghost" title={t("procPermSet")} aria-label={`${t("procPermSet")} ${p.name}`}
                onClick={() => setExpand(expand?.pid === p.pid && expand.kind === "perm" ? null : { pid: p.pid, kind: "perm" })}>★</button>
              <button className="btn small ghost" disabled={!p.started} aria-expanded={expand?.pid === p.pid && expand.kind === "affinity"}
                onClick={() => { setExpand(expand?.pid === p.pid && expand.kind === "affinity" ? null : { pid: p.pid, kind: "affinity" }); setAffinityText(""); }}>
                {t("procCores")}
              </button>
            </div>
          </td>
        </tr>
        {expand?.pid === p.pid && expand.kind === "affinity" && (
          <tr>
            <td colSpan={6} style={{ background: "var(--bg2)" }}>
              <div className="row">
                <span className="muted" style={{ fontSize: 12 }}>{t("procCores")} (0-{(data?.coreCount ?? 1) - 1}), {t("procCoresEg")}:</span>
                <input className="select" aria-label={t("procCores")} value={affinityText} onChange={(e) => setAffinityText(e.target.value)} style={{ width: 160 }} />
                <button className="btn small" onClick={() => {
                  const mask = parseCores(affinityText, data?.coreCount ?? 0);
                  if (!mask) { setMsg(t("procCoresInvalid")); return; }
                  // Decimal string: BigInt masks exceed the JS
                  // number precision the JSON encoder could carry.
                  void act("", () => api.procAffinity(p.pid, p.started!, mask.toString()), `✔ ${p.name}: ${t("procCores")} ${affinityText}`);
                  setExpand(null);
                }}>{t("set")}</button>
              </div>
            </td>
          </tr>
        )}
        {expand?.pid === p.pid && expand.kind === "perm" && (
          <tr>
            <td colSpan={6} style={{ background: "var(--bg2)" }}>
              <div className="row">
                <span className="muted" style={{ fontSize: 12 }}>{t("procPermDesc")} <b>{p.name}</b> {t("procPermSuffix")}</span>
                <select className="select" value={permPrio} onChange={(e) => setPermPrio(e.target.value)} style={{ padding: "4px 8px" }}>
                  {PERM_PRIORITIES.map((pr) => <option key={pr} value={pr}>{pr}</option>)}
                </select>
                <button className="btn small" onClick={() => {
                  void act("", () => api.permPrioritySet(p.name, permPrio), `✔ ${p.name}: ${t("procPermSet")} (${permPrio})`);
                  setExpand(null);
                }}>{t("procPermSet")}</button>
                {permFor && (
                  <button className="btn small ghost" onClick={() => {
                    void act("", () => api.permPriorityRemove(p.name), `✔ ${p.name}: ${t("procPermRemove")}`);
                    setExpand(null);
                  }}>{t("procPermRemove")}</button>
                )}
              </div>
            </td>
          </tr>
        )}
      </React.Fragment>
    );
  };

  const row = (g: Group) => {
    const starters = (scan?.starters ?? []).filter((s) => g.category === "program" && s.group && s.group === groupId(g));
    const auto = starters.filter((s) => s.enabled && s.advice !== "never");
    const undo = starters.filter((s) => active.has(s.key));
    const isOpen = opened.has(g.key);
    const starting = starters.filter((s) => s.enabled).map((s) => `${kinds[s.kind]} (${s.label})`).join(", ");
    const safety = g.closable.length ? x(g.suggested ? "safeProgram" : "safeChoice") : x(g.category === "service" ? "safeService" : "safeNever");
    return (
      <React.Fragment key={g.key}>
        <tr>
          <td title={g.procs[0].path}>
            <button className="btn small ghost" aria-expanded={isOpen} aria-label={`${x("details")}: ${g.label}`} style={{ padding: "2px 7px", marginRight: 8 }}
              onClick={() => setOpened((old) => { const next = new Set(old); if (!next.delete(g.key)) next.add(g.key); return next; })}>{isOpen ? "▾" : "▸"}</button>
            <b>{g.label}</b>
            <div className="muted" style={{ fontSize: 11, paddingLeft: 34 }}>
              <span>{names[g.category]}. {safety} {g.procs.some(p => p.own) && x("ownCpu")}</span>{starting && <span> {x("startedBy", { list: starting })}</span>}
            </div>
          </td>
          <td>{g.procs.length}</td>
          <td style={{ color: g.cpu > 20 ? "var(--orange)" : undefined }}>{g.procs.every(p => p.own) ? "—" : g.cpu}</td>
          <td className="muted">{g.memMb} MB</td>
          <td>
            {auto.length > 0 && (
              <button className="btn small ghost" disabled={!scan?.revision || !admin || !!busy} onClick={() => {
                const text = x("noAutoConfirm", { name: g.label, list: auto.map((s) => `${kinds[s.kind]} (${s.label})`).join(", ") });
                if (window.confirm(text)) void act(g.key, () => starts(() => api.procLevelApply(5, auto.map((s) => s.key), false)), `✔ ${g.label}: ${x("startsManual")}`);
              }}>{x("noAuto")}</button>
            )}
            {undo.length > 0 && (
              <button className="btn small ghost" disabled={!scan?.revision || !admin || !!busy}
                onClick={() => act(g.key, () => starts(() => api.procLevelUndo(undo.map((s) => s.key))), `✔ ${g.label}: ${x("stRestored")}`)}>{x("undo")}</button>
            )}
          </td>
          <td>
            {!g.closable.length ? (
              <span className="muted" style={{ fontSize: 11 }}>{t("procProtected")}</span>
            ) : busy === g.key ? <Spinner /> : confirming?.key === g.key ? (
              <>
                <div style={{ fontSize: 11, marginBottom: 4 }}>{x("endConfirm")}</div>
                <button className="btn small danger" onClick={() => end(confirming)}>{t("confirm")}</button>{" "}
                <button className="btn small ghost" onClick={() => setConfirming(null)}>✕</button>
              </>
            ) : (
              <button className="btn small ghost" disabled={!!busy} onClick={() => setConfirming(g)}>{t("procKill")}</button>
            )}
          </td>
        </tr>
        {isOpen && g.procs.map(controls)}
      </React.Fragment>
    );
  };

  return (
    <>
      <h1 className="page-title">{t("procTitle")}</h1>
      <div className="page-sub">{t("procSub")}</div>

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))", gap: 12, marginBottom: 14 }}>
        <Stat label={x("total")} value={data ? data.processes.length : <Spinner />} />
        {(["program", "service", "driver", "windows"] as Category[]).map((c) => {
          const own = groups.filter((g) => g.category === c);
          const sum = (f: (g: Group) => number) => own.reduce((s, g) => s + f(g), 0);
          return <Stat key={c} label={names[c]} value={data ? sum((g) => g.procs.length) : "…"} sub={data ? `${(sum((g) => g.memMb) / 1024).toFixed(1)} GB · ${sum((g) => g.cpu).toFixed(1)} % CPU` : undefined} />;
        })}
      </div>

      <ProcessLevels mode={mode} requestExpert={requestExpert} scan={scan && data ? { ...scan, now: { ...scan.now, processes: data.processes.length } } : scan} groups={groups} admin={admin} scanning={scanning} reload={reload} />

      <Card title={x("listTitle")} style={{ marginTop: 14 }}>
        <div className="row" style={{ marginBottom: 10 }}>
          <input className="select" placeholder={t("procFilter")} aria-label={t("procFilter")} value={filter} onChange={(e) => setFilter(e.target.value)} style={{ width: 180 }} />
          {(["all", "program", "service", "driver", "windows"] as const).map((c) => (
            <button key={c} className={`btn small ${category === c ? "" : "ghost"}`} aria-pressed={category === c} onClick={() => setCategory(c)}>{c === "all" ? x("all") : names[c]}</button>
          ))}
          <select className="select" value={sortKey} onChange={(e) => setSortKey(e.target.value as typeof sortKey)}>
            <option value="memMb">{t("sortRam")}</option>
            <option value="cpu">{t("sortCpu")}</option>
            <option value="count">{x("total")}</option>
          </select>
          <button className="btn ghost small" onClick={() => void reload()}>{t("procRefresh")}</button>
          <span className="muted" style={{ fontSize: 12 }}>{t("procAutoRefresh")}</span>
          <select className="select" value={interval} onChange={(e) => setIntervalMs(+e.target.value)} style={{ padding: "4px 8px" }}>
            {INTERVALS.map((i) => <option key={i.v} value={i.v}>{i.label || t("procIntervalOff")}</option>)}
          </select>
        </div>
        {msg && <div role="status" style={{ color: msg.startsWith("✔") ? "var(--green)" : "var(--yellow)", fontSize: 12, whiteSpace: "pre-line", marginBottom: 8 }}>{msg}</div>}
        <StillOpen groups={stillOpen} onDone={() => { setStillOpen([]); void load(); }} />
        <ErrorBanner msg={loadError} onRetry={load} />

        {!data && !loadError && <Spinner />}
        {data && (
          <ScrollTable>
            <thead>
              <tr>
                <th scope="col">{t("procProcess")}</th>
                <th scope="col">{x("total")}</th>
                <th scope="col">{t("procColCpu")}</th>
                <th scope="col">RAM</th>
                <th scope="col"></th>
                <th scope="col"></th>
              </tr>
            </thead>
            <tbody>
              {shown.map(row)}
              {!shown.length && !loadError && (q || category !== "all") && (
                <tr><td colSpan={6}>{x("noMatches")}{" "}
                  <button className="btn small ghost" onClick={() => { setFilter(""); setCategory("all"); }}>{x("clearFilters")}</button>
                </td></tr>
              )}
            </tbody>
          </ScrollTable>
        )}
      </Card>
    </>
  );
}
