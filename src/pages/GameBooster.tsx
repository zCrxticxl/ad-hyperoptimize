import React, { useEffect, useState } from "react";
import { api } from "../api";
import { Card, Spinner, ErrorBanner } from "../components/ui";
import { HwWarnings } from "../components/HwWarnings";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";

export default function GameBooster({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const [games, setGames]       = useState<any[]>([]);
  const [bg, setBg]             = useState<any[]>([]);
  const [selBg, setSelBg]       = useState<Set<number>>(new Set());
  const [confirmKill, setConfirmKill] = useState(false);
  const [loading, setLoading]   = useState(true);
  const [boosted, setBoosted]   = useState<number | null>(null);
  const [boostActive, setBoostActive] = useState(false);
  const [busy, setBusy]         = useState(false);
  const [log, setLog]           = useState("");
  const [quickEntries, setQuickEntries] = useState<any[]>([]);
  const [qbToken, setQbToken]   = useState<Record<string, string>>({});
  const [qbConfirm, setQbConfirm] = useState<string | null>(null);
  const [qbBusy, setQbBusy]     = useState<number | null>(null);
  const [loadErr, setLoadErr]   = useState("");

  const refresh = async () => {
    setLoading(true);
    setLoadErr("");
    try {
      const [g, b, status] = await Promise.all([
        api.gameboostRunningGames(),
        api.gameboostBackgroundProcs(),
        api.gameboostGetStatus(),
      ]);
      setGames(g.games ?? []);
      setBg(b.procs ?? []);
      setBoosted(status?.pid ?? null);
      const failed = status?.error ?? g.error ?? b.error;
      if (failed) throw new Error(failed);
      setBoostActive(!!status?.active);
      setQuickEntries(status?.quick ?? []);
    } catch (e: any) {
      setLoadErr(`${t("readFailed")} ${e?.message ?? String(e)}`);
    } finally { setLoading(false); }
  };

  useEffect(() => { refresh(); }, []);

  const act = async (fn: () => Promise<string>) => {
    setBusy(true);
    try { setLog(await fn()); }
    catch (e: any) { setLog(String(e)); }
    finally { setBusy(false); }
  };

  const toggleBg = (pid: number) => {
    setSelBg(prev => {
      const n = new Set(prev);
      if (n.has(pid)) n.delete(pid); else n.add(pid);
      return n;
    });
  };

  const selectAllBg = () => setSelBg(new Set(bg.map((p: any) => p.Id)));
  const clearSelBg  = () => setSelBg(new Set());
  const gameKey = (g: { Id: number; started: string }) => `${g.Id}:${g.started}`;

  const quickBoost = async (g: any) => {
    setQbBusy(g.Id);
    try {
      const r = await api.quickBoostStart(g.Id, g.started);
      setQbToken(prev => ({ ...prev, [gameKey(g)]: r.restoreToken }));
      const closed = (r.killedBackground ?? []).join(", ");
      // e.g. priority change denied by anti-cheat: report it, don't hide it.
      const skippedRaw = r.skipped;
      const skipped = Array.isArray(skippedRaw)
        ? skippedRaw.map((x: any) => typeof x === "string" ? x : x?.reason ? `${x.name ?? x.id ?? ""} ${x.reason}`.trim() : JSON.stringify(x)).join("; ")
        : skippedRaw ? String(skippedRaw) : "";
      let msg = closed ? `${t("gameboostQuickBoostActive")} · ${t("gameboostQuickBoostClosed")} ${closed}` : t("gameboostQuickBoostActive");
      if (skipped) msg += ` · ${t("gameboostSkipped")}: ${skipped}`;
      setLog(msg);
    } catch (e: any) { setLog(String(e)); }
    finally { setQbBusy(null); setQbConfirm(null); await refresh(); }
  };

  const undoQuickBoost = async (g: any) => {
    const token = qbToken[gameKey(g)];
    if (!token) return;
    setQbBusy(g.Id);
    try {
      await api.quickBoostRevert(token);
      setQbToken(prev => { const n = { ...prev }; delete n[gameKey(g)]; return n; });
      setLog(t("gameboostQuickBoostUndone"));
    } catch (e: any) { setLog(String(e)); }
    finally { setQbBusy(null); await refresh(); }
  };

  return (
    <>
      <h1 className="page-title">🎮 {t("gameboostTitle")}</h1>
      <div className="page-sub">
        {t("gameboostSub")}
        {!admin && <span style={{ color: "var(--orange)" }}> · {t("gameboostAdminHint")}</span>}
      </div>
      <HwWarnings page="game_booster" />
      <ErrorBanner msg={loadErr} onRetry={refresh} />

      {/* Running games */}
      <Card title={t("gameboostDetectedGames")} style={{ marginBottom: 14 }}>
        {loading ? <Spinner /> : games.length === 0 ? (
          <div className="muted">{loadErr ? "-" : t("gameboostNoHeavyProcs")}</div>
        ) : games.map((g: any) => (
          <div key={gameKey(g)} className="row" style={{ padding: "8px 0", borderBottom: "1px solid var(--border)", gap: 12, alignItems: "center" }}>
            <div style={{ flex: 1 }}>
              <div style={{ fontWeight: 600, fontSize: 13 }}>
                {g.Name}
                {boosted === g.Id && (
                  <span style={{ marginLeft: 8, fontSize: 11, color: "var(--green)", fontWeight: 700 }}>● {t("gameboostBoosted")}</span>
                )}
              </div>
              <div className="muted" style={{ fontSize: 11 }}>
                PID {g.Id} · {g.memMb} MB RAM · {g.priority}
                {g.MainWindowTitle && ` · "${g.MainWindowTitle}"`}
              </div>
            </div>
            {boosted !== g.Id ? (
              <button
                className="btn small"
                disabled={busy}
                onClick={() => act(async () => {
                  const r = await api.gameboostStart(g.Id);
                  setBoosted(g.Id);
                  setBoostActive(true);
                  refresh();
                  return r;
                })}
              >
                {busy ? <><Spinner /> …</> : `⚡ ${t("gameboostBoost")}`}
              </button>
            ) : (
              <button
                className="btn small ghost danger"
                disabled={busy}
                onClick={() => act(async () => {
                  const r = await api.gameboostStop();
                  setBoosted(null);
                  setBoostActive(false);
                  refresh();
                  return r;
                })}
              >
                {busy ? "…" : `⏹ ${t("gameboostStopBoost")}`}
              </button>
            )}
            {qbToken[gameKey(g)] ? (
              <button className="btn small ghost" disabled={qbBusy === g.Id} onClick={() => undoQuickBoost(g)}>
                {qbBusy === g.Id ? <Spinner /> : t("gameboostQuickBoostUndo")}
              </button>
            ) : qbConfirm === gameKey(g) ? (
              <>
                <span className="muted" style={{ fontSize: 11 }}>{t("gameboostQuickBoostConfirm")}</span>
                <button className="btn small" disabled={qbBusy === g.Id} onClick={() => quickBoost(g)}>
                  {qbBusy === g.Id ? <Spinner /> : t("apply")}
                </button>
                <button className="btn small ghost" onClick={() => setQbConfirm(null)}>{t("cancel")}</button>
              </>
            ) : (
              <button className="btn small ghost" disabled={busy || qbBusy !== null || !g.started} onClick={() => setQbConfirm(gameKey(g))}>
                {t("gameboostQuickBoost")}
              </button>
            )}
          </div>
        ))}
        <div className="row" style={{ marginTop: 10, gap: 8 }}>
          <button className="btn small ghost" onClick={refresh} disabled={loading}>↺ {t("gameboostRefresh")}</button>
          {(boostActive || quickEntries.length > 0) && (
            <button
              className="btn small ghost danger"
              disabled={busy}
              onClick={() => act(async () => {
                try { return await api.gameboostStopAll(); }
                finally { setQbToken({}); await refresh(); }
              })}
            >
              ⏹ {t("gameboostStopAllBoosts")}
            </button>
          )}
        </div>
      </Card>

      {quickEntries.map(entry => <div className="row" key={entry.id}>
        <span>{entry.tweak_name}</span>
        <button className="btn small ghost" disabled={busy || qbBusy !== null} onClick={() => act(async () => {
          try { await api.quickBoostRevert(entry.id); setQbToken({}); return t("gameboostQuickBoostUndone"); }
          finally { await refresh(); }
        })}>{t("gameboostQuickBoostUndo")}</button>
      </div>)}

      {/* Background killers */}
      <Card title={`${t("gameboostBgProcsToKill")} (${bg.length} ${t("gameboostFound")})`}>
        {loading ? <Spinner /> : bg.length === 0 ? (
          <div className="muted">{loadErr ? "-" : t("gameboostNoKnownBloat")}</div>
        ) : (
          <>
            <div className="row" style={{ gap: 8, marginBottom: 10, flexWrap: "wrap" }}>
              <button className="btn small ghost" onClick={selectAllBg}>{t("gameboostSelectAll")}</button>
              <button className="btn small ghost" onClick={clearSelBg}>{t("gameboostClear")}</button>
              <div style={{ flex: 1 }} />
              {!confirmKill ? (
                <button
                  className="btn small danger"
                  disabled={!selBg.size || busy}
                  onClick={() => setConfirmKill(true)}
                >
                  {busy ? "…" : `💀 ${t("gameboostKill")} (${selBg.size})`}
                </button>
              ) : (
                <>
                  <span style={{ color: "var(--yellow)", fontSize: 13 }}>⚠ {t("gameboostKillConfirm")} ({selBg.size})</span>
                  <button
                    className="btn small danger"
                    disabled={busy}
                    onClick={() => { setConfirmKill(false); act(async () => {
                      const r = await api.gameboostKillBackground([...selBg]);
                      setSelBg(new Set());
                      await refresh();
                      return r;
                    }); }}
                  >
                    {busy ? "…" : t("gameboostKillConfirmBtn")}
                  </button>
                  <button className="btn small ghost" onClick={() => setConfirmKill(false)} disabled={busy}>{t("cancel")}</button>
                </>
              )}
            </div>
            {bg.map((p: any) => (
              <label
                key={p.Id}
                className="row"
                style={{ gap: 10, padding: "5px 0", cursor: "pointer", borderBottom: "1px solid var(--border)", alignItems: "center" }}
              >
                <input
                  type="checkbox"
                  checked={selBg.has(p.Id)}
                  onChange={() => toggleBg(p.Id)}
                />
                <span style={{ flex: 1, fontSize: 13, fontWeight: 500 }}>{p.Name}</span>
                <span className="muted" style={{ fontSize: 11 }}>
                  {p.memMb > 0 ? `${p.memMb} MB RAM` : ""}
                </span>
              </label>
            ))}
          </>
        )}
      </Card>

      {log && (
        <div className="mono muted" style={{ fontSize: 12, marginTop: 12 }}>{engineText(log, lang)}</div>
      )}

      <div className="muted" style={{ fontSize: 12, marginTop: 14 }}>
        {t("gameboostFooterBoost")}
        {" "}{t("gameboostFooterStop")}
        {" "}{t("gameboostFooterKilled")}
      </div>
      <div className="muted" style={{ fontSize: 12, marginTop: 6 }}>
        <b>{t("gameboostQuickBoost")}:</b> {t("gameboostQuickBoostWhat")} {t("gameboostQuickBoostWhy")} {t("gameboostQuickBoostRisk")}
      </div>
    </>
  );
}
