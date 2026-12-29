import React, { useEffect, useState } from "react";
import { api } from "../../api";
import { Card, Spinner } from "../ui";
import { useLang } from "../../i18n";

type Drive = { letter: string; volumeId?: string; paths?: string[]; media: string; bus: string; size: number; free: number };
type Game = { name: string; launcher: string; path: string; drive: string | null; volumeId?: string | null };

/** Where installed games live and what those drives are. */
export function StorageCard() {
  const { t } = useLang();
  const [data, setData] = useState<{ games: Game[]; drives: Drive[]; trimEnabled: boolean | null; error?: string; storageError?: string } | null>(null);
  const load = () => { setData(null); api.gameStorageCheck().then(setData).catch((e) => setData({ games: [], drives: [], trimEnabled: null, error: String(e) })); };
  useEffect(load, []);

  const drive = (g: Game) => data?.drives.find((d) => g.volumeId
    ? d.volumeId?.toLowerCase() === g.volumeId.toLowerCase()
    : g.drive && d.letter.toUpperCase() === g.drive.toUpperCase());
  const freePct = (d: Drive) => (d.size > 0 ? Math.round((d.free / d.size) * 100) : null);
  const issues = (d?: Drive) => {
    if (!d) return [];
    const out: string[] = [];
    if (d.media === "HDD") out.push(t("stoHdd"));
    if (d.bus === "USB") out.push(t("stoUsb"));
    const f = freePct(d);
    if (f != null && f < 10) out.push(t("stoFull").replace("{p}", String(f)));
    return out;
  };
  const used = new Set((data?.games ?? []).map(drive).filter(Boolean));
  const unresolved = (data?.games ?? []).filter((g) => !drive(g));

  return (
    <Card title={t("stoTitle")}>
      <div className="row" style={{ justifyContent: "space-between", marginBottom: 8 }}>
        <div className="muted" style={{ fontSize: 12 }}>{t("stoDesc")}</div>
        <button aria-label={t("refresh2")} className="btn small ghost" onClick={load}>↺</button>
      </div>
      {!data && <Spinner />}
      {data?.error && <div style={{ color: "var(--red)", fontSize: 12 }}>{data.error}</div>}
      {data?.storageError && <div style={{ color: "var(--orange)", fontSize: 12 }}>{data.storageError}</div>}
      {data && !data.error && (
        <>
          {data.drives.filter((d) => used.has(d)).map((d) => {
            const f = freePct(d);
            const bad = issues(d);
            return (
              <div key={d.volumeId || d.letter} style={{ padding: "6px 0", borderBottom: "1px solid var(--border)", overflowWrap: "anywhere" }}>
                <div className="row" style={{ gap: 10, flexWrap: "wrap" }}>
                  <b>{d.letter ? `${d.letter}:` : d.paths?.[0] || d.volumeId}</b>
                  <span style={{ fontSize: 12 }}>{d.media || "?"} · {d.bus || "?"}</span>
                  <span className="muted" style={{ fontSize: 12 }}>{f != null ? `${f} % ${t("stoFree")}` : ""}</span>
                  {bad.length > 0 && <span style={{ fontSize: 12, color: "var(--orange)" }}>{bad.join(" · ")}</span>}
                </div>
                <div className="muted" style={{ fontSize: 12, marginTop: 2 }}>
                  {data.games.filter((g) => drive(g) === d).map((g) => g.name).join(", ")}
                </div>
              </div>
            );
          })}
          {unresolved.length > 0 && <div style={{ padding: "6px 0", overflowWrap: "anywhere" }}>
            <b>{t("stoUnknownVolume")}</b>
            {unresolved.map((g) => <div className="muted" key={`${g.launcher}:${g.path}`} style={{ fontSize: 12 }}>{g.name} · {g.path}</div>)}
          </div>}
          {data.games.length === 0 && <div className="muted">{t("stoNoGames")}</div>}
          {data.drives.some((d) => used.has(d) && d.media === "HDD") && (
            <div className="muted" style={{ fontSize: 12, marginTop: 8 }}>● {t("stoHddHint")}</div>
          )}
          <div style={{ fontSize: 12, marginTop: 8, color: data.trimEnabled === false ? "var(--orange)" : undefined }}>
            TRIM: {data.trimEnabled == null ? t("stoUnknown") : data.trimEnabled ? t("stoTrimOn") : t("stoTrimOff")}
          </div>
          <div className="muted" style={{ fontSize: 11, marginTop: 6 }}>{t("stoSources")}</div>
        </>
      )}
    </Card>
  );
}
