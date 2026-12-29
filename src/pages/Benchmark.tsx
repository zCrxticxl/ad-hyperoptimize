import React, { useEffect, useState } from "react";
import { api } from "../api";
import { ErrorBanner, Spinner, Card, ActionBtn } from "../components/ui";
import { useLang } from "../i18n";
import { FpsMeasure } from "../components/FpsMeasure";

export default function Benchmark() {
  const { t } = useLang();

  const KINDS = [
    { id: "cpu", name: t("benchKindCpuName"), desc: t("benchKindCpuDesc") },
    { id: "memory", name: t("benchKindMemoryName"), desc: t("benchKindMemoryDesc") },
    { id: "disk", name: t("benchKindDiskName"), desc: t("benchKindDiskDesc") },
  ];

  const [results, setResults] = useState<Record<string, any>>({});
  const [history, setHistory] = useState<any[] | null>(null);
  // One benchmark at a time: parallel runs would measure each other.
  const [running, setRunning] = useState<string | null>(null);

  const [loadError, setLoadError] = useState("");
  const loadHistory = async () => {
    setLoadError("");
    setHistory(null);
    try {
      const rows = await api.benchHistory();
      if (!Array.isArray(rows)) throw new Error(t("repIncomplete"));
      setHistory(rows);
    } catch (e) { setLoadError(String(e)); }
  };
  useEffect(() => { loadHistory(); }, []);

  const fmt = (r: any) => {
    if (!r) return null;
    switch (r.kind) {
      case "cpu":
        return <>{t("benchSingle")}: <b>{r.singleMBs} MB/s</b> · {t("benchMulti")} ({r.threads}t): <b>{r.multiMBs} MB/s</b> · {t("benchScaling")} ×{r.scaling}</>;
      case "memory":
        return <>{t("benchCopyBandwidth")}: <b>{r.copyGBs} GB/s</b></>;
      case "disk":
        // -1 = that half of the disk test could not run.
        return <>{t("benchWrite")}: <b>{r.seqWriteMBs >= 0 ? `${r.seqWriteMBs} MB/s` : "-"}</b> · {t("benchRead")}: <b>{r.seqReadMBs >= 0 ? `${r.seqReadMBs} MB/s` : "-"}</b> <span className="muted">({r.note})</span></>;
    }
  };

  return (
    <>
      <h1 className="page-title">{t("benchTitle")}</h1>
      <div className="page-sub">
        {t("benchSub")}
      </div>

      <FpsMeasure />

      {KINDS.map((k) => (
        <Card title={k.name} key={k.id} style={{ marginBottom: 14 }}>
          <div className="muted" style={{ marginBottom: 10 }}>{k.desc}</div>
          <div className="row">
            <ActionBtn
              label={t("benchRunButton")}
              disabled={running !== null}
              onRun={async () => {
                setRunning(k.id);
                try {
                  const r = await api.runBenchmark(k.id);
                  setResults((x) => ({ ...x, [k.id]: r }));
                  loadHistory();
                } finally { setRunning(null); }
              }}
            />
            <ErrorBanner msg={results[k.id]?.historyError} />
            <span>{fmt(results[k.id]) ?? <span className="muted">{t("benchNotRunYet")}</span>}</span>
          </div>
        </Card>
      ))}

      <Card title={`${t("benchHistoryTitle")} (${history?.length ?? "—"} ${t("benchRuns")}), ${t("benchBeforeAfter")}`}>
        {loadError ? <ErrorBanner msg={loadError} onRetry={loadHistory} /> : !history ? <Spinner /> :
        <table className="tbl">
          <thead><tr><th scope="col">{t("benchColTime")}</th><th scope="col">{t("benchColTest")}</th><th scope="col">{t("benchColResult")}</th></tr></thead>
          <tbody>
            {[...history].reverse().slice(0, 25).map((h, i) => (
              <tr key={i}>
                <td className="muted">{h.time ? new Date(h.time).toLocaleString() : "-"}</td>
                <td>{h.kind}</td>
                <td>{fmt(h)}</td>
              </tr>
            ))}
            {history.length === 0 && <tr><td colSpan={3} className="muted">{t("benchNoRuns")}</td></tr>}
          </tbody>
        </table>}
      </Card>
    </>
  );
}
