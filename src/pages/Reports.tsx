import React, { useState } from "react";
import { api } from "../api";
import { Card, ActionBtn, RawJson, Spinner, ErrorBanner } from "../components/ui";
import { useLang } from "../i18n";
import { RecoveryTimeline } from "../components/RecoveryTimeline";

function ReportCheck({ label, load }: { label: string; load: () => Promise<unknown> }) {
  const { t } = useLang();
  const [busy, setBusy] = useState(false);
  const [data, setData] = useState<unknown>();
  const [error, setError] = useState("");

  async function run() {
    setBusy(true);
    setError("");
    setData(undefined);
    try {
      const result = await load();
      setData(result);
      // DISM and event log sections can fail independently of the IPC call.
      const sections = result && typeof result === "object" ? Object.values(result) : [];
      if (result == null) setError(t("repIncomplete"));
      for (const part of [result, ...sections]) {
        if (part && typeof part === "object" && "error" in part) {
          setError(String(part.error || t("repIncomplete")));
          break;
        }
      }
    } catch (e) {
      const message = e instanceof Error ? e.message : e;
      setError(typeof message === "string" && message.trim() ? message : t("repIncomplete"));
    } finally {
      setBusy(false);
    }
  }

  return <>
    <ErrorBanner msg={error} />
    <button className="btn ghost small" onClick={run} disabled={busy}>
      {busy ? <><Spinner /> {t("loading")}</> : error ? t("retryCheck") : label}
    </button>
    {data != null && <RawJson data={data} />}
  </>;
}

export default function Reports() {
  const { t } = useLang();
  const [report, setReport] = useState<any | null>(null);

  return (
    <>
      <h1 className="page-title">{t("repTitle")}</h1>
      <div className="page-sub">{t("repSub")}</div>
      <RecoveryTimeline />

      <Card title={t("repGenerateReport")}>
        <div className="row">
          <ActionBtn
            label={t("repGenerateHtmlJson")}
            onRun={async () => setReport(await api.generateReport())}
          />
          {report && (
            <>
              <button className="btn ghost" onClick={() => api.openPath(report.htmlPath)}>{t("repOpenHtml")}</button>
              <button className="btn ghost" onClick={() => api.openPath(report.jsonPath)}>{t("repOpenJson")}</button>
            </>
          )}
        </div>
        {report && <div className="muted mt mono">{report.htmlPath}</div>}
        <div className="muted mt">{t("repPrintHint")}</div>
      </Card>


      <div className="grid grid-2 mt">
        <Card title={t("repSystemRestorePoints")}>
          <ReportCheck label={t("repLoadRestorePoints")} load={api.listRestorePoints} />
        </Card>
        <Card title={t("repComponentHealth")}>
          <ReportCheck label={t("repCheckComponentStore")} load={api.componentHealth} />
        </Card>
      </div>

      <Card title={t("repEventLogCorrelation")} style={{ marginTop: 14 }}>
        <ReportCheck label={t("repAnalyzeEventLogs")} load={api.eventLogs} />
      </Card>
    </>
  );
}
