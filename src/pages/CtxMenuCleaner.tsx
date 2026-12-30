import React, { useEffect, useState } from "react";
import { api } from "../api";
import { Card, ErrorBanner, Spinner, Switch } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";

export default function CtxMenuCleaner({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const [data, setData]     = useState<any>(null);
  const [busy, setBusy]     = useState<string | null>(null);
  const [log, setLog]       = useState("");
  const [bulkBusy, setBulkBusy] = useState(false);

  const [loadError, setLoadError] = useState("");
  const load = async () => {
    setLoadError("");
    setData(null);
    try {
      const result = await api.ctxmenuList();
      if (result?.error || !Array.isArray(result?.entries)) throw new Error(result?.error || t("repIncomplete"));
      setData(result);
    } catch (e) { setLoadError(String(e)); }
  };
  useEffect(() => { load(); }, []);

  const toggle = async (entry: any, enable: boolean) => {
    setBusy(entry.path);
    try {
      setLog(await api.ctxmenuToggle(entry.path, enable));
      await load();
    } catch (e: any) { setLog(String(e)); }
    finally { setBusy(null); }
  };

  const disableAll = async () => {
    if (!window.confirm(t("ctxmenuDisableAllConfirm"))) return;
    setBulkBusy(true);
    try { setLog(await api.ctxmenuDisableAll()); await load(); }
    catch (e: any) { setLog(String(e)); }
    finally { setBulkBusy(false); }
  };

  const enableAll = async () => {
    if (!window.confirm(t("ctxmenuReenableAllConfirm"))) return;
    setBulkBusy(true);
    try { setLog(await api.ctxmenuEnableAll()); await load(); }
    catch (e: any) { setLog(String(e)); }
    finally { setBulkBusy(false); }
  };

  const entries: any[] = data?.entries ?? [];
  const present  = entries.filter(e => e.present);
  const disabled = present.filter(e => !e.enabled).length;
  const enabled  = present.filter(e =>  e.enabled).length;

  return (
    <>
      <h1 className="page-title">☰ {t("ctxmenuTitle")}</h1>
      <div className="page-sub">
        {t("ctxmenuSub")}
        {!admin && <span style={{ color: "var(--orange)" }}> · {t("ctxmenuAdminHint")}</span>}
      </div>

      <Card title={!data ? t("ctxmenuEntries") : `${t("ctxmenuEntries")} · ${enabled} ${t("ctxmenuActive")} · ${disabled} ${t("ctxmenuDisabled")}`}>
        {loadError ? <ErrorBanner msg={loadError} onRetry={load} /> : !data ? <Spinner /> : (
          <>
            <div className="row" style={{ gap: 8, marginBottom: 14 }}>
              <button className="btn small danger" onClick={disableAll} disabled={bulkBusy || !!busy || !admin}>
                {bulkBusy ? "…" : `⛔ ${t("ctxmenuDisableAllBloat")}`}
              </button>
              <button className="btn small ghost" onClick={enableAll} disabled={bulkBusy || !!busy}>
                ↩ {t("ctxmenuReenableAll")}
              </button>
              <button aria-label={t("refresh2")} className="btn small ghost" onClick={load} disabled={bulkBusy || !!busy}>↺</button>
            </div>

            {entries.map((e: any) => (
              <div
                key={e.path}
                className="row"
                style={{
                  padding: "8px 0",
                  borderBottom: "1px solid var(--border)",
                  alignItems: "flex-start",
                  gap: 12,
                  opacity: !e.present ? 0.4 : 1,
                }}
              >
                <div style={{ flex: 1 }}>
                  <div className="row" style={{ alignItems: "center", gap: 8, marginBottom: 2 }}>
                    <b style={{ fontSize: 13 }}>{engineText(e.name, lang)}</b>
                    {e.admin && <span className="muted" style={{ fontSize: 10 }}>[{t("ctxmenuAdminTag")}]</span>}
                    {e.bulk && <span className="muted" style={{ fontSize: 10 }}>[{t("ctxmenuBulkTag")}]</span>}
                    {!e.present && <span className="muted" style={{ fontSize: 10 }}>[{t("ctxmenuNotInstalledTag")}]</span>}
                  </div>
                  <div className="muted" style={{ fontSize: 12 }}>{engineText(e.desc, lang)}</div>
                </div>

                {e.present && (
                  <Switch
                    on={e.enabled}
                    label={engineText(e.name, lang)}
                    busy={busy === e.path}
                    disabled={bulkBusy || !!busy || (e.admin && !admin)}
                    onChange={(next) => toggle(e, next)}
                  />
                )}
              </div>
            ))}

            {log && (
              <div className="muted" style={{ fontSize: 11, marginTop: 10 }}>{engineText(log, lang)}</div>
            )}

            <div className="muted" style={{ fontSize: 12, marginTop: 14 }}>
              {t("ctxmenuFooterRestart")}
              {" "}{t("ctxmenuFooterNotInstalled")}
            </div>
          </>
        )}
      </Card>
    </>
  );
}
