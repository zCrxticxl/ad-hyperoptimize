import React, { useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import { Card, Spinner } from "../components/ui";
import { useLang } from "../i18n";
import { benchRows, CARD_COLORS, CARD_H, CARD_W, CardColor, CardLabels, drawCard, fpsRows, hardwareSpecs } from "../lib/pcCard";

export default function PcCard({ go }: { go: (id: string) => void }) {
  const { t, lang } = useLang();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [hw, setHw] = useState<any>(null);
  const [history, setHistory] = useState<any[]>([]);
  const [games, setGames] = useState<{ game: string; metrics: any[] }[]>([]);
  const [loadError, setLoadError] = useState("");
  const [loading, setLoading] = useState(true);
  const [name, setName] = useState("");
  const [color, setColor] = useState<CardColor>("violet");
  const [showBench, setShowBench] = useState(true);
  const [showFps, setShowFps] = useState(true);
  const [game, setGame] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string; path?: string } | null>(null);

  useEffect(() => {
    let alive = true;
    (async () => {
      const errors: string[] = [];
      try {
        const [profile, bench, fps] = await Promise.all([
          api.hwProfile().catch(() => null),
          api.benchHistory().catch((e) => { errors.push(String(e)); return []; }),
          api.fpsRuns().catch((e) => ({ runs: [], error: String(e) })),
        ]);
        if (!alive) return;
        setHw(profile);
        setHistory(Array.isArray(bench) ? bench : []);
        if (fps?.error) errors.push(String(fps.error));
        const names = new Set<string>();
        for (const row of fps?.runs ?? []) {
          if (typeof row?.game !== "string") throw new Error(t("repIncomplete"));
          names.add(row.game);
        }
        const compared = await Promise.all([...names].map(async game => ({
          game, metrics: (await api.fpsCompare(game))?.metrics ?? [],
        })));
        if (alive) setGames(compared);
      } catch (e) {
        errors.push(String(e));
      } finally {
        if (alive) { setLoadError(errors.join(" · ")); setLoading(false); }
      }
    })();
    return () => { alive = false; };
  }, []);

  const labels: CardLabels = {
    cores: t("pcCores"), storage: t("pcStorage"), single: t("benchSingle"), multi: t("benchMulti"),
    memory: t("pcMemory"), disk: t("pcDisk"), avg: t("fpsMetric_avgFps"), low: t("fpsMetric_low1Fps"), noise: t("pcNoise"),
  };
  const specs = useMemo(() => hardwareSpecs(hw, labels), [hw, lang]);
  const bench = useMemo(() => benchRows(history, labels, lang), [history, lang]);
  const comparisons = useMemo(() => games.flatMap(g => fpsRows(g.game, g.metrics, labels, lang) ?? []), [games, lang]);
  const fps = comparisons.find(c => c.game === game) ?? comparisons[0] ?? null;
  const ready = !loading && specs.length > 0;

  useEffect(() => {
    const ctx = canvas.current?.getContext("2d");
    if (!ctx || !ready) return;
    drawCard(ctx, { title: name.trim() || "My PC", specs, bench: showBench ? bench : [], fps: showFps ? fps : null }, color);
  }, [ready, name, color, specs, bench, fps, showBench, showFps]);

  const png = () => new Promise<Blob>((resolve, reject) => {
    if (!canvas.current) return reject(new Error("no canvas"));
    canvas.current.toBlob(b => b ? resolve(b) : reject(new Error("PNG")), "image/png");
  });
  const run = async (work: () => Promise<{ ok: boolean; text: string; path?: string }>) => {
    setBusy(true); setNote(null);
    try { setNote(await work()); }
    catch (e) { setNote({ ok: false, text: String(e) }); }
    finally { setBusy(false); }
  };
  const copy = () => run(async () => {
    await navigator.clipboard.write([new ClipboardItem({ "image/png": await png() })]);
    return { ok: true, text: t("pcCopied") };
  });
  const save = () => run(async () => {
    const path = await api.cardSave(Array.from(new Uint8Array(await (await png()).arrayBuffer())));
    return { ok: true, text: `${t("pcSaved")} ${path}`, path };
  });

  return (
    <>
      <h1 className="page-title">{t("navPcCard")}</h1>
      <div className="page-sub">{t("pcSub")}</div>
      {loading && <Spinner />}
      {loadError && <div role="alert" className="warn-banner">{loadError}</div>}
      {!loading && !ready && <div role="alert" className="warn-banner">{t("pcFailed")}</div>}
      {ready && (
        <>
          <Card style={{ marginBottom: 14 }}>
            <div className="row" style={{ gap: 14, flexWrap: "wrap", alignItems: "center" }}>
              <input className="select" value={name} maxLength={40} placeholder={t("pcName")} aria-label={t("pcName")}
                style={{ minWidth: 240 }} onChange={e => setName(e.target.value)} />
              <div className="row" role="group" aria-label={t("pcColor")} style={{ gap: 6 }}>
                {(Object.keys(CARD_COLORS) as CardColor[]).map(c => (
                  <button key={c} aria-label={`${t("pcColor")}: ${c}`} aria-pressed={c === color} onClick={() => setColor(c)}
                    style={{ width: 28, height: 28, borderRadius: 14, cursor: "pointer", background: `linear-gradient(135deg, ${CARD_COLORS[c].join(", ")})`, border: `2px solid ${c === color ? "#fff" : "transparent"}` }} />
                ))}
              </div>
              <label><input type="checkbox" checked={showBench && bench.length > 0} disabled={!bench.length} onChange={e => setShowBench(e.target.checked)} /> {t("pcShowBench")}</label>
              <label><input type="checkbox" checked={showFps && !!fps} disabled={!fps} onChange={e => setShowFps(e.target.checked)} /> {t("pcShowFps")}</label>
              {comparisons.length > 1 && showFps && (
                <select className="select" aria-label={t("pcShowFps")} value={fps?.game} onChange={e => setGame(e.target.value)}>
                  {comparisons.map(c => <option key={c.game}>{c.game}</option>)}
                </select>
              )}
            </div>
            {(!bench.length || !fps) && (
              <p className="muted" style={{ marginBottom: 0 }}>
                {[!bench.length && t("pcNoBench"), !fps && `${t("pcShowFps")}: ${t("pcNoFps")}`].filter(Boolean).join(" ")}{" "}
                <button className="text-action" onClick={() => go("benchmark")}>{t("pcOpenBench")}</button>
              </p>
            )}
          </Card>
          <canvas ref={canvas} width={CARD_W} height={CARD_H} role="img" aria-label={t("pcAlt")}
            style={{ width: "100%", maxWidth: 900, borderRadius: 12, border: "1px solid var(--border)", display: "block" }} />
          <div className="row mt" style={{ gap: 8, flexWrap: "wrap" }}>
            <button className="btn" disabled={busy} onClick={() => void copy()}>{t("pcCopy")}</button>
            <button className="btn ghost" disabled={busy} onClick={() => void save()}>{t("pcSave")}</button>
            {note?.path && <button className="btn ghost" onClick={() => void api.openPath(note.path!).catch(e => setNote({ ok: false, text: String(e) }))}>{t("pcShow")}</button>}
          </div>
          {note && <p role="status" style={{ color: note.ok ? "var(--green)" : "var(--red)", wordBreak: "break-all" }}>{note.text}</p>}
          <p className="muted" style={{ fontSize: 12 }}>{t("pcPrivacy")}</p>
        </>
      )}
    </>
  );
}
