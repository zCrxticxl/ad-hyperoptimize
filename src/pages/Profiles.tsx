import React, { useEffect, useState } from "react";
import { api } from "../api";
import { ErrorBanner, Card, Badge, Spinner } from "../components/ui";
import { useLang, TKey } from "../i18n";
import { localizeTweak } from "../localize";
import { engineText } from "../lib/engineText";

function delta(before?: number, after?: number) {
  // The disk benchmark reports -1 when it could not run: no delta then.
  if (!before || !after || before <= 0 || after <= 0) return null;
  const pct = ((after - before) / before) * 100;
  const color = Math.abs(pct) < 3 ? "var(--muted)" : pct > 0 ? "var(--green)" : "var(--red)";
  return (
    <span style={{ color, fontWeight: 600 }}>
      {pct > 0 ? "+" : ""}{pct.toFixed(1)}%
    </span>
  );
}

export default function Profiles({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const tweakName = (id: string) => {
    const name = (profiles ?? []).flatMap((p: any) => p.tweaks).find((tw: any) => tw.id === id)?.name ?? id;
    return localizeTweak({ id, name, description: "" }, lang).name;
  };
  const [profiles, setProfiles] = useState<any[] | null>(null);
  const [result, setResult] = useState<any | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const [loadError, setLoadError] = useState("");
  const load = async () => {
    setLoadError("");
    setProfiles(null);
    try {
      const rows = await api.profileList();
      if (!Array.isArray(rows)) throw new Error(t("repIncomplete"));
      setProfiles(rows);
    } catch (e) { setLoadError(String(e)); }
  };
  useEffect(() => {
    load();
  }, []);

  const run = async (id: string, withBench: boolean) => {
    if (busy || !admin) return;
    setBusy(true);
    setResult({ running: true, withBench });
    try {
      setResult(await api.profileApply(id, withBench));
    } catch (e: any) {
      setResult({ error: String(e) });
    } finally {
      setConfirm(null);
      await load();
      setBusy(false);
    }
  };

  const revert = async (id: string) => {
    if (busy || !admin) return;
    setBusy(true);
    setResult({ running: true, withBench: false });
    try {
      setResult(await api.profileRevert(id));
    } catch (e: any) {
      setResult({ error: String(e) });
    } finally {
      await load();
      setBusy(false);
    }
  };

  const b = result?.benchBefore;
  const a = result?.benchAfter;

  return (
    <>
      <h1 className="page-title">{t("profilesTitle")}</h1>
      <div className="page-sub">{t("profilesSub")}</div>

      {loadError ? <ErrorBanner msg={loadError} onRetry={load} /> : !profiles && <Spinner />}
      {!admin && <div style={{ color: "var(--yellow)", marginBottom: 10, fontSize: 13 }}>{t("adminRestart")}</div>}

      <div className="grid grid-3">
        {(profiles ?? []).map((p) => (
          <Card title={engineText(p.name, lang)} key={p.id}>
            <div className="muted" style={{ fontSize: 12, lineHeight: 1.5, minHeight: 70 }}>{engineText(p.desc, lang)}</div>
            <div className="mt">
              <strong>{p.tweaks.filter((tw: any) => tw.status === "applied").length} / {p.tweaks.length} · {t("hcSt_applied")}</strong>
              {p.tweaks.map((tw: any, i: number) => (
                <div key={i} style={{ fontSize: 12, padding: "2px 0" }}>
                  <Badge cls={`st-${tw.status}`}>{t(`hcSt_${tw.status ?? "unknown"}` as TKey)}</Badge>{" "}
                  {tweakName(tw.id)}
                </div>
              ))}
            </div>
            <div className="row mt">
              {confirm === p.id ? (
                <>
                  <button className="btn small danger" disabled={busy || !admin} onClick={() => run(p.id, true)}>
                    {t("profilesWithBench")}
                  </button>
                  <button className="btn small" disabled={busy || !admin} onClick={() => run(p.id, false)}>
                    {t("profilesJustApply")}
                  </button>
                  <button className="btn small ghost" onClick={() => setConfirm(null)}>✕</button>
                </>
              ) : (
                <button
                  className="btn small"
                  disabled={busy || !admin}
                  onClick={() => setConfirm(p.id)}
                >
                  {t("profilesApply")}
                </button>
              )}
              {p.ownedCount > 0 && (
                <button
                  className="btn small ghost"
                  disabled={busy || !admin}
                  onClick={() => revert(p.id)}
                >
                  {t("profRevertBtn")}
                </button>
              )}
            </div>
          </Card>
        ))}
      </div>

      {result?.running && (
        <Card title={t("profilesRunning")} style={{ marginTop: 14 }}>
          <Spinner />{" "}
          <span className="muted">
            {result.withBench ? t("profilesRunningBench") : t("profilesRunningApply")}
          </span>
        </Card>
      )}

      {result && !result.running && !result.error && (
        <Card title={t("profilesResult")} style={{ marginTop: 14 }}>
          {result.restorePoint && (
            <div className={result.restorePointFailed ? "" : "muted"} style={result.restorePointFailed ? { color: "var(--orange)" } : undefined}>
              🛟 {result.restorePointFailed ? `${t("profRestorePointFailed")}: ` : ""}{engineText(result.restorePoint, lang)}
            </div>
          )}
          {result.warning && <div style={{ color: "var(--yellow)", marginTop: 6 }}>⚠ {engineText(result.warning, lang)}</div>}
          <div className="mt">
            {result.applied && <span style={{ color: "var(--green)" }}>✔ {result.applied.length} {t("profilesApplied")} </span>}
            {result.skipped?.length > 0 && <span className="muted">· {result.skipped.length} {t("profilesAlreadyActive")} </span>}
            {result.reverted && <span style={{ color: "var(--green)" }}>✔ {result.reverted.length} {t("profilesReverted")} </span>}
            {result.hwSkipped?.length > 0 && (
              <div className="muted mt">
                {t("profHwSkipped")}:
                {result.hwSkipped.map((s: any, i: number) => (
                  <div key={i}>○ {tweakName(s.id)}: {engineText(s.reason, lang)}</div>
                ))}
              </div>
            )}
            {result.failed?.length > 0 && (
              <div style={{ color: "var(--red)" }} className="mt">
                {result.failed.map((f: any, i: number) => (
                  <div key={i}>✘ {tweakName(f.id)}: {engineText(f.error, lang)}</div>
                ))}
              </div>
            )}
          </div>
          {b && a && (
            <table className="tbl mt">
              <thead><tr><th scope="col">Benchmark</th><th scope="col">{t("profilesBefore")}</th><th scope="col">{t("profilesAfter")}</th><th scope="col">Δ</th></tr></thead>
              <tbody>
                <tr>
                  <td>{t("profBenchCpuSingle")}</td><td>{b.cpu.singleMBs}</td><td>{a.cpu.singleMBs}</td>
                  <td>{delta(b.cpu.singleMBs, a.cpu.singleMBs)}</td>
                </tr>
                <tr>
                  <td>{t("profBenchCpuMulti")}</td><td>{b.cpu.multiMBs}</td><td>{a.cpu.multiMBs}</td>
                  <td>{delta(b.cpu.multiMBs, a.cpu.multiMBs)}</td>
                </tr>
                <tr>
                  <td>{t("profBenchRamCopy")}</td><td>{b.memory.copyGBs}</td><td>{a.memory.copyGBs}</td>
                  <td>{delta(b.memory.copyGBs, a.memory.copyGBs)}</td>
                </tr>
                <tr>
                  <td>{t("profBenchDiskWrite")}</td><td>{b.disk.seqWriteMBs}</td><td>{a.disk.seqWriteMBs}</td>
                  <td>{delta(b.disk.seqWriteMBs, a.disk.seqWriteMBs)}</td>
                </tr>
                <tr>
                  <td>{t("profBenchDiskRead")}</td><td>{b.disk.seqReadMBs}</td><td>{a.disk.seqReadMBs}</td>
                  <td>{delta(b.disk.seqReadMBs, a.disk.seqReadMBs)}</td>
                </tr>
              </tbody>
            </table>
          )}
          {result.benchNote && b && <div className="muted mt" style={{ fontSize: 12 }}>{engineText(result.benchNote, lang)}</div>}
        </Card>
      )}
      {result?.error && (
        <Card title={t("profilesError")} style={{ marginTop: 14 }}>
          <div style={{ color: "var(--red)" }}>{engineText(result.error, lang)}</div>
        </Card>
      )}
    </>
  );
}
