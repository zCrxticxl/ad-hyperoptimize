import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { Card, Spinner } from "../components/ui";
import { useLang, TKey } from "../i18n";
import { engineText } from "../lib/engineText";
import { APP_CATEGORIES, AppCategory, AppSort, categorize, sortApps } from "../lib/appCategory";

/** Stable row identity: the registry key path when the backend provides it,
 * otherwise hive + name + version + uninstall command (names alone collide). */
const appKey = (a: any): string =>
  a.uninstallKey ?? a.keyPath ?? a.regKey ?? a.psPath ?? `${a.hive ?? ""}|${a.name ?? ""}|${a.version ?? ""}|${a.uninstallString ?? ""}`;

type UninstStatus = { state: "launched" | "error"; msg: string; app: any };

function fmtMb(mb: number) {
  if (!mb) return "";
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)} GB`;
  return `${mb} MB`;
}

export default function AppUninstaller({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const [apps, setApps]             = useState<any[]>([]);
  const [loading, setLoading]       = useState(true);
  const [loadErr, setLoadErr]       = useState("");
  const [search, setSearch]         = useState("");
  const [category, setCategory]     = useState<AppCategory | null>(null);
  const [sortBy, setSortBy]         = useState<AppSort>("name");
  const [busy, setBusy]             = useState<string | null>(null);
  const [log, setLog]               = useState<Record<string, string>>({});
  // Per-app uninstall outcome, keyed by appKey: "error" must never unlock the
  // leftover scan that only makes sense after an uninstaller actually ran.
  const [status, setStatus]         = useState<Record<string, UninstStatus>>({});
  const statusRef = useRef<Record<string, UninstStatus>>({});
  const putStatus = (key: string, s: UninstStatus) => {
    statusRef.current = { ...statusRef.current, [key]: s };
    setStatus(statusRef.current);
  };
  // leftover scanning
  const [scanning, setScanning]     = useState<string | null>(null);
  const [leftovers, setLeftovers]   = useState<Record<string, any[]>>({});
  const [selLeft, setSelLeft]       = useState<Record<string, Set<string>>>({});
  const [cleaning, setCleaning]     = useState<string | null>(null);
  const [confirmClean, setConfirmClean] = useState<string | null>(null);

  const load = async () => {
    setConfirmClean(null);
    setLoading(true);
    setLoadErr("");
    try {
      const d = await api.uninstallerList();
      if (d.error) throw new Error(d.error);
      const fresh: any[] = (d.apps ?? []).map((app: any) => ({ ...app, installDate: String(app.installDate ?? "") }));
      // Keep rows of apps uninstalled in this session so their leftovers can
      // still be scanned after they vanish from the registry list.
      const present = new Set(fresh.map(appKey));
      const gone = Object.entries(statusRef.current)
        .filter(([k, s]) => s.state === "launched" && !present.has(k))
        .map(([, s]) => ({ ...s.app, removed: true }));
      setApps([...fresh, ...gone]);
    } catch (e: any) {
      setLoadErr(String(e));
      setApps([]);
    } finally { setLoading(false); }
  };

  useEffect(() => { load(); }, []);

  const withCat = useMemo(() => apps.map(a => ({ ...a, category: categorize(a) })), [apps]);
  const counts = useMemo(() => {
    const c: Partial<Record<AppCategory, number>> = {};
    for (const a of withCat) c[a.category as AppCategory] = (c[a.category as AppCategory] ?? 0) + 1;
    return c;
  }, [withCat]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    const hits = withCat.filter(a =>
      (!category || a.category === category) &&
      (!q || a.name?.toLowerCase().includes(q) || a.publisher?.toLowerCase().includes(q))
    );
    return sortApps(hits, sortBy);
  }, [withCat, search, category, sortBy]);

  const uninstall = async (app: any) => {
    if (!app.uninstallString) return;
    if (!window.confirm(`${t("uninstConfirmTitle")} "${app.name}"?\n\n${t("uninstConfirmBody")}`)) return;
    const key = appKey(app);
    setBusy(key);
    let ok = false;
    try {
      const msg = await api.uninstallApp(app.uninstallString, app.hive === "HKCU");
      putStatus(key, { state: "launched", msg, app });
      ok = true;
    } catch (e: any) {
      putStatus(key, { state: "error", msg: String(e), app });
    } finally { setBusy(null); }
    if (ok) await load();
  };

  // Installed for this account only: the app runs as administrator and never
  // starts such uninstallers itself. "launched" enables the leftover scan once
  // the app has disappeared from the list.
  const uninstallInWindows = async (app: any) => {
    const key = appKey(app);
    try {
      await api.openWindowsSettings("appsfeatures");
      putStatus(key, { state: "launched", msg: t("uninstWindowsHint"), app });
    } catch (e: any) {
      putStatus(key, { state: "error", msg: String(e), app });
    }
  };

  const scanLeft = async (app: any) => {
    const key = appKey(app);
    setScanning(key);
    setConfirmClean(null);
    setLog(prev => ({ ...prev, [key]: "" }));
    setLeftovers(prev => { const next = { ...prev }; delete next[key]; return next; });
    setSelLeft(prev => ({ ...prev, [key]: new Set<string>() }));
    try {
      const d = await api.scanLeftovers(app.name, app.publisher ?? "", app.installLocation ?? "");
      if (d.error) throw new Error(d.error);
      // The scanner also returns name-only folders and registry keys. With
      // namesakes only a distinct install directory identifies this row.
      const normalize = (path: string) => path.trim().replace(/^"|"$/g, "").replace(/\\+$/, "").toLowerCase();
      const others = apps.filter(a => appKey(a) !== key && a.name.toLowerCase() === app.name.toLowerCase());
      const location = normalize(app.installLocation ?? "");
      const items: any[] = (d.leftovers ?? []).filter((item: any) => !others.length ||
        (item.type === "folder" && location && normalize(item.path) === location &&
          others.every(a => normalize(a.installLocation ?? "") !== location)));
      if (d.ambiguous || items.length < d.leftovers?.length) setLog(prev => ({ ...prev, [key]: t("uninstAmbiguous") }));
      setLeftovers(prev => ({ ...prev, [key]: items }));
    } catch (error) {
      setLog(prev => ({ ...prev, [key]: String(error) }));
    } finally { setScanning(null); }
  };

  const cleanLeft = async (key: string) => {
    const sel = selLeft[key];
    if (confirmClean !== key || !sel?.size || ![...sel].every(path =>
      leftovers[key]?.some(item => item.path === path))) return;
    setCleaning(key);
    setConfirmClean(null);
    try {
      const msg = await api.cleanLeftovers([...sel]);
      setLog(prev => ({ ...prev, [key]: msg }));
      setLeftovers(prev => ({ ...prev, [key]: (prev[key] ?? []).filter(item => !sel.has(item.path)) }));
      setSelLeft(prev => ({ ...prev, [key]: new Set<string>() }));
    } catch (e: any) {
      setLog(prev => ({ ...prev, [key]: String(e) }));
    } finally { setCleaning(null); }
  };

  const toggleLeft = (key: string, path: string) => {
    setConfirmClean(null);
    setSelLeft(prev => {
      const next = new Set(prev[key] ?? []);
      if (next.has(path)) next.delete(path); else next.add(path);
      return { ...prev, [key]: next };
    });
  };

  return (
    <>
      <h1 className="page-title">🗑 {t("uninstTitle")}</h1>
      <div className="page-sub">
        {t("uninstSub")}
        · {apps.length} {t("uninstAppsInstalled")}
      </div>

      <Card title="">
        <div className="row" style={{ gap: 8, marginBottom: 12 }}>
          <input
            aria-label={t("uninstSearchPlaceholder")} placeholder={`${t("uninstSearchPlaceholder")} ${apps.length} ${t("uninstAppsWord")}…`}
            value={search}
            onChange={e => setSearch(e.target.value)}
            style={{ flex: 1, padding: "5px 10px", fontSize: 13, background: "var(--bg2)", border: "1px solid var(--border)", borderRadius: 4, color: "var(--fg)" }}
          />
          <select value={sortBy} onChange={e => setSortBy(e.target.value as AppSort)} aria-label={t("uninstSort")}
            style={{ padding: "5px 8px", fontSize: 12, background: "var(--bg2)", border: "1px solid var(--border)", borderRadius: 4, color: "var(--fg)" }}>
            {(["name", "size", "date", "publisher"] as AppSort[]).map(k => (
              <option key={k} value={k}>{t(`uninstSort_${k}` as TKey)}</option>
            ))}
          </select>
          <button className="btn small ghost" onClick={load} disabled={loading}>↺ {t("uninstRefresh")}</button>
        </div>
        {!loading && apps.length > 0 && (
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 12 }}>
            <button className={`btn small ${category ? "ghost" : ""}`} onClick={() => setCategory(null)}>
              {t("uninstCatAll")} ({apps.length})
            </button>
            {APP_CATEGORIES.filter(c => counts[c]).map(c => (
              <button key={c} className={`btn small ${category === c ? "" : "ghost"}`} onClick={() => setCategory(category === c ? null : c)}>
                {t(`uninstCat_${c}` as TKey)} ({counts[c]})
              </button>
            ))}
            <span className="muted" style={{ fontSize: 11, alignSelf: "center" }}>{t("uninstCatHint")}</span>
          </div>
        )}

        {loading ? (
          <div className="row" style={{ gap: 10 }}><Spinner /><span className="muted">{t("uninstScanning")}</span></div>
        ) : loadErr ? (
          <div style={{ color: "var(--red)", marginBottom: 10 }}>{loadErr}</div>
        ) : filtered.length === 0 ? (
          <div className="muted">{t("uninstNoApps")}{search || category ? ` ${t("uninstMatchingFilter")}` : ""}.</div>
        ) : (
          <div style={{ maxHeight: "65vh", overflowY: "auto" }}>
            {filtered.map((app: any) => {
              const key = appKey(app);
              const st = status[key];
              const appLog = log[key];
              const { installDate } = app;
              const appLeft = leftovers[key] ?? [];
              const appSel = selLeft[key] ?? new Set<string>();
              const wasLaunched = st?.state === "launched" && app.removed === true;

              return (
                <div key={key} style={{ borderBottom: "1px solid var(--border)", padding: "8px 0", opacity: app.removed ? 0.75 : 1 }}>
                  <div className="row" style={{ alignItems: "center", gap: 10 }}>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ fontWeight: 600, fontSize: 13 }}>{app.name}</div>
                      <div className="muted" style={{ fontSize: 11 }}>
                        {app.publisher && <span>{app.publisher}</span>}
                        {app.version && <span> · v{app.version}</span>}
                        {app.sizeMb > 0 && <span> · {fmtMb(app.sizeMb)}</span>}
                        {/^\d{8}$/.test(installDate) && <span> · {installDate.slice(6, 8)}.{installDate.slice(4, 6)}.{installDate.slice(0, 4)}</span>}
                        {!category && app.category !== "other" && <span> · {t(`uninstCat_${app.category}` as TKey)}</span>}
                      </div>
                    </div>

                    {wasLaunched ? (
                      <button
                        className="btn small ghost"
                        onClick={() => scanLeft(app)}
                        disabled={scanning !== null || cleaning !== null}
                      >
                        {scanning === key ? <><Spinner /> {t("uninstScanningShort")}</> : `🔍 ${t("uninstScanLeftovers")}`}
                      </button>
                    ) : app.hive === "HKCU" ? (
                      <button className="btn small ghost" title={t("uninstWindowsHint")} onClick={() => uninstallInWindows(app)}>
                        {t("uninstInWindows")} ↗
                      </button>
                    ) : (
                      <button
                        className="btn small ghost danger"
                        onClick={() => uninstall(app)}
                        disabled={busy !== null || !app.uninstallString}
                      >
                        {busy === key ? "…" : t("uninstUninstallBtn")}
                      </button>
                    )}
                  </div>

                  {st && (
                    <div className="mono" style={{ fontSize: 11, marginTop: 4, color: st.state === "error" ? "var(--red)" : "var(--muted)" }}>{engineText(st.msg, lang)}</div>
                  )}
                  {appLog && (
                    <div className="mono muted" style={{ fontSize: 11, marginTop: 4 }}>{appLog}</div>
                  )}

                  {wasLaunched && appLeft.length > 0 && (
                    <div style={{ marginTop: 8, padding: 8, background: "var(--bg2)", borderRadius: 4, border: "1px solid var(--border)" }}>
                      <div className="row" style={{ marginBottom: 6, alignItems: "center", gap: 8 }}>
                        <span style={{ fontSize: 12, fontWeight: 600 }}>{appLeft.length} {t("uninstLeftoversFound")}</span>
                        <div style={{ flex: 1 }} />
                        {confirmClean !== key ? (
                          <button
                            className="btn small danger"
                            onClick={() => setConfirmClean(key)}
                            disabled={!appSel.size || cleaning !== null || scanning !== null}
                          >
                            {cleaning === key ? "…" : `🗑 ${t("uninstClean")} (${appSel.size})`}
                          </button>
                        ) : (
                          <>
                            <span style={{ color: "var(--yellow)", fontSize: 12 }}>⚠ {t("uninstConfirmClean")} ({appSel.size})</span>
                            <button className="btn small danger" onClick={() => cleanLeft(key)} disabled={cleaning === key}>
                              {cleaning === key ? "…" : t("uninstConfirmCleanBtn")}
                            </button>
                            <button className="btn small ghost" onClick={() => setConfirmClean(null)} disabled={cleaning === key}>{t("cancel")}</button>
                          </>
                        )}
                      </div>
                      {appLeft.map((item: any) => (
                        <label key={item.path} className="row" style={{ gap: 8, padding: "2px 0", cursor: "pointer", alignItems: "center" }}>
                          <input
                            type="checkbox"
                            checked={appSel.has(item.path)}
                            onChange={() => toggleLeft(key, item.path)}
                          />
                          <span style={{ fontSize: 11, color: "var(--fg)" }}>
                            [{item.type}]
                          </span>
                          <span className="mono muted" style={{ fontSize: 10, flex: 1, wordBreak: "break-all" }}>
                            {item.path}
                          </span>
                        </label>
                      ))}
                    </div>
                  )}

                  {wasLaunched && !appLog && leftovers[key] !== undefined && appLeft.length === 0 && scanning !== key && (
                    <div className="muted" style={{ fontSize: 11, marginTop: 4 }}>
                      {t("uninstNoLeftovers")}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Card>
    </>
  );
}
