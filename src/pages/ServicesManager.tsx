import React, { useEffect, useMemo, useState } from "react";
import { api } from "../api";
import { Card, ScrollTable, Spinner, Badge, ErrorBanner } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

type Service = {
  name: string; displayName: string; status: string;
  startType: string; description: string; isBloat: boolean; bloatReason: string;
  protected: boolean; origin: "windows" | "thirdparty";
};

const STATUS_CLS: Record<string, string> = {
  Running: "st-applied", Stopped: "st-unknown", Paused: "st-medium",
};
const START_OPTIONS = ["Automatic", "AutomaticDelayedStart", "Manual", "Disabled"];
/** Never part of the bulk "disable bloat" action: disabling them is a no-op on
 * most systems (RemoteRegistry is already off) or breaks Windows Insider /
 * MDM enrollment and push (wisvc, dmwappushservice). Microsoft gives no guidance
 * on disabling the last three. Still adjustable per row. */
const BULK_EXCLUDE = new Set(["wisvc", "dmwappushservice", "remoteregistry", "wsaifabricsvc", "whesvc", "wuqisvc"]);
const bulkCandidate = (s: Service) => s.isBloat && !s.protected && s.startType !== "Disabled" && !BULK_EXCLUDE.has(s.name.toLowerCase());

export default function ServicesManager({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const startLabel = (type: string) => engineText(type === "AutomaticDelayedStart" ? "Automatic (delayed)" : type, lang);
  const [services, setServices] = useState<Service[]>([]);
  const [loading, setLoading]   = useState(true);
  const [tab, setTab]           = useState<"bloat" | "third" | "all">("bloat");
  const [search, setSearch]     = useState("");
  const [busy, setBusy]         = useState<string | null>(null);
  const [err, setErr]           = useState("");
  const [readError, setReadError] = useState("");
  const count = (n: number) => readError || loading ? "—" : n;
  const [log, setLog]           = useState<string[]>([]);
  useEffect(() => {
    if (focusId) { setTab("all"); setSearch(""); }
  }, [focusId]);
  useFeatureFocus(focusId, !loading && services.length > 0);

  const push = (m: string) =>
    setLog(l => [`[${new Date().toLocaleTimeString()}] ${m}`, ...l.slice(0, 99)]);

  const refresh = () => {
    setLoading(true);
    setReadError("");
    api.servicesList()
      .then((r: any) => {
        if (r.error) throw new Error(String(r.error));
        setServices(r.services ?? []);
      })
      .catch(e => { setServices([]); setReadError(String(e)); })
      .finally(() => setLoading(false));
  };
  useEffect(() => { refresh(); }, []);

  const visible = useMemo(() => {
    let list = tab === "bloat" ? services.filter(s => s.isBloat)
      : tab === "third" ? services.filter(s => s.origin === "thirdparty")
      : services;
    if (search.trim()) {
      const q = search.toLowerCase();
      list = list.filter(s =>
        s.name.toLowerCase().includes(q) ||
        s.displayName.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q)
      );
    }
    return list;
  }, [services, tab, search]);

  const bloatCount  = useMemo(() => services.filter(s => s.isBloat).length, [services]);
  const thirdCount  = useMemo(() => services.filter(s => s.origin === "thirdparty").length, [services]);
  const runCount    = useMemo(() => services.filter(s => s.status === "Running").length, [services]);
  const bloatActive = useMemo(() => services.filter(s => s.isBloat && s.status === "Running").length, [services]);

  const doSetStartup = async (svc: Service, startupType: string, refreshAfter = true) => {
    setErr("");
    setBusy(svc.name + "_startup");
    push(`${svc.displayName}: → ${startLabel(startupType)}…`);
    try {
      await api.serviceSetStartup(svc.name, startupType);
      push(`✔ ${svc.displayName}: ${startLabel(startupType)}`);
    } catch (e) {
      const message = engineText(String(e), lang);
      push(`✘ ${svc.displayName}: ${message}`);
      setErr(message);
    } finally { setBusy(null); if (refreshAfter) refresh(); }
  };

  const doControl = async (svc: Service, action: string) => {
    setErr("");
    setBusy(svc.name + "_ctrl");
    push(`${svc.displayName}: ${action}…`);
    try {
      await api.serviceControl(svc.name, action);
      push(`✔ ${svc.displayName}: ${action} OK`);
    } catch (e) {
      const message = engineText(String(e), lang);
      push(`✘ ${svc.displayName}: ${message}`);
      setErr(message);
      return;
    } finally { setBusy(null); }
    refresh();
  };

  const disableBloat = async () => {
    const candidates = services.filter(bulkCandidate);
    if (!candidates.length) return;
    const hidden = candidates.filter(s => !visible.includes(s)).length;
    const notice = lang === "de" ? "Davon durch die Suche ausgeblendet" : "Hidden by the search";
    const names = candidates.map(s => s.displayName && s.displayName !== s.name ? `${s.displayName} (${s.name})` : s.name);
    const message = t("svcBulkConfirm").replace("{n}", String(candidates.length));
    if (!window.confirm([message, hidden ? `${notice}: ${hidden}` : "", ...names].join("\n"))) return;
    for (const s of candidates) {
      await doSetStartup(s, "Disabled", false);
    }
    refresh();
  };

  return (
    <>
      <h1 className="page-title">{t("svcTitle")}</h1>
      <div className="page-sub">{t("svcSub")}</div>

      {!admin && <div className="warn-banner">{t("svcAdminWarn")}</div>}
      <ErrorBanner msg={readError} onRetry={refresh} />
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}

      {!loading && (
        <div className="stat-row" style={{ marginBottom: 12 }}>
          <div className="stat-card"><div className="stat-val">{count(services.length)}</div><div className="stat-lbl">{t("svcTotal")}</div></div>
          <div className="stat-card"><div className="stat-val" style={{ color: "var(--green)" }}>{count(runCount)}</div><div className="stat-lbl">{t("svcRunning")}</div></div>
          <div className="stat-card"><div className="stat-val" style={{ color: "var(--yellow)" }}>{count(bloatCount)}</div><div className="stat-lbl">{t("svcBloat")}</div></div>
          <div className="stat-card"><div className="stat-val" style={{ color: "var(--accent)" }}>{count(thirdCount)}</div><div className="stat-lbl">{t("schedThird")}</div></div>
          <div className="stat-card"><div className="stat-val" style={{ color: bloatActive > 0 ? "var(--yellow)" : "var(--green)" }}>{count(bloatActive)}</div><div className="stat-lbl">{t("svcBloatActive")}</div></div>
        </div>
      )}

      <div style={{ display: "flex", gap: 8, alignItems: "center", marginBottom: 12, flexWrap: "wrap" }}>
        <button className={`btn small ${tab === "bloat" ? "" : "ghost"}`} onClick={() => setTab("bloat")}>
          {t("svcBloatTab")} ({count(bloatCount)})
        </button>
        <button className={`btn small ${tab === "third" ? "" : "ghost"}`} onClick={() => setTab("third")}>
          {t("schedThird")} ({count(thirdCount)})
        </button>
        <button className={`btn small ${tab === "all" ? "" : "ghost"}`} onClick={() => setTab("all")}>
          {t("svcAllTab")} ({count(services.length)})
        </button>
        <input
          className="search-input"
          aria-label={t("search")} placeholder={t("search")}
          value={search}
          onChange={e => setSearch(e.target.value)}
          style={{ flex: 1, minWidth: 160 }}
        />
        {tab === "bloat" && (
          <button className="btn small" disabled={loading || !!busy || !admin || !services.some(bulkCandidate)} onClick={disableBloat}>
            {t("svcDisableAll")}
          </button>
        )}
        <button aria-label={t("refresh2")} className="btn ghost small" disabled={loading || !!busy} onClick={refresh}>{t("refresh")}</button>
      </div>

      {loading && <><Spinner /> <span className="muted">{t("svcLoading")}</span></>}

      {!loading && !readError && (
        <Card title={`${t(tab === "bloat" ? "svcBloatTab" : tab === "third" ? "schedThird" : "svcAllTab")} · ${visible.length}`}>
          <ScrollTable className="svc-tbl">
            <thead><tr><th scope="col">{t("navServices")}</th><th scope="col">{t("svcActions")}</th></tr></thead>
            <tbody>
              {visible.map(svc => {
                const isBusy = busy === svc.name + "_startup" || busy === svc.name + "_ctrl";
                const stopDisabled = !!busy || !admin || svc.protected;
                const protectedHint = svc.protected ? engineText(`${svc.name} is protected and cannot be stopped or restarted.`, lang) : undefined;
                const running = svc.status === "Running";
                const tip = [svc.description, svc.bloatReason].filter(Boolean).join("\n");
                return (
                  <tr key={svc.name} data-focus-id={svc.name} style={{ opacity: svc.status === "Stopped" ? 0.72 : 1 }}>
                    <td style={{ maxWidth: 0 }}>
                      <div className="svc-cell-name" title={tip}>
                        <span className="svc-name">{svc.displayName}</span>
                        <span className="muted svc-sname">({svc.name})</span>
                      </div>
                      {svc.isBloat && (
                        <span className="svc-badge risk-Medium" title={engineText(svc.bloatReason, lang)}>{t("svcBloatTab")}</span>
                      )}
                      {svc.isBloat && BULK_EXCLUDE.has(svc.name.toLowerCase()) && (
                        <span className="svc-badge svc-third" title={t("svcSingleHint")}>{t("svcSingle")}</span>
                      )}
                      {svc.origin === "thirdparty" && (
                        <span className="svc-badge svc-third" title={t("schedThird")}>{t("schedThird")}</span>
                      )}
                      <Badge cls={STATUS_CLS[svc.status] ?? "st-unknown"}>{engineText(svc.status, lang)}</Badge>
                    </td>
                    <td className="svc-cell-ctl">
                      <select
                        className="sel" aria-label={t("svcActions") + " · " + svc.displayName}
                        value={svc.startType}
                        disabled={!!busy || isBusy || !admin}
                        onChange={e => {
                          const next = e.target.value;
                          if (next === "Disabled" && !window.confirm(t("svcDisableConfirm").replace("{name}", svc.displayName || svc.name))) return;
                          doSetStartup(svc, next);
                        }}
                        title={startLabel(svc.startType)}
                      >
                        {START_OPTIONS.map(o => <option key={o} value={o}>{startLabel(o)}</option>)}
                      </select>
                      {running ? (
                        <button className="btn small ghost" disabled={stopDisabled} title={protectedHint} onClick={() => doControl(svc, "stop")}>
                          {isBusy ? <Spinner /> : t("svcStop")}
                        </button>
                      ) : (
                        <button className="btn small" disabled={!!busy || isBusy || !admin || svc.startType === "Disabled"} onClick={() => doControl(svc, "start")}>
                          {isBusy ? <Spinner /> : t("svcStart")}
                        </button>
                      )}
                      <button className="btn small ghost" disabled={stopDisabled || !running} onClick={() => doControl(svc, "restart")} aria-label={t("svcRestart") + " · " + svc.displayName} title={protectedHint ?? t("svcRestart")}>
                        {isBusy ? <Spinner /> : "↺"}
                      </button>
                    </td>
                  </tr>
                );
              })}
              {visible.length === 0 && (
                <tr><td colSpan={2} className="muted" style={{ textAlign: "center", padding: "20px 0" }}>
                  {search ? t("svcNoResults") : tab === "bloat" ? t("svcNoBloat") : "—"}
                </td></tr>
              )}
            </tbody>
          </ScrollTable>
        </Card>
      )}

      {log.length > 0 && (
        <div className="mt">
          <Card title={t("log")}>
            <div className="mono muted" style={{ fontSize: 11, lineHeight: 1.8, maxHeight: 160, overflowY: "auto" }}>
              {log.map((l, i) => (
                <div key={i} style={{ color: l.includes("✔") ? "var(--green)" : l.includes("✘") ? "var(--red)" : undefined }}>{l}</div>
              ))}
            </div>
          </Card>
        </div>
      )}
    </>
  );
}
