import React, { useEffect, useState } from "react";
import { api } from "../api";
import { Card, Spinner, Badge, Switch, ErrorBanner } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

export default function Startup({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const [items, setItems] = useState<any[] | null>(null);
  const [readError, setReadError] = useState("");
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  useFeatureFocus(focusId, items !== null);

  const SCOPE_LABEL: Record<string, string> = {
    copilot_startup_task: t("scopeAppTask"),
    store_startup_task: t("scopeAppTask"),
    hkcu_run: t("scopeHkcuRun"),
    hklm_run: t("scopeHklmRun"),
    hklm_run32: t("scopeHklmRun32"),
    folder_user: t("scopeFolderUser"),
    folder_common: t("scopeFolderCommon"),
  };

  const load = () => api.startupList()
    .then((result) => {
      setItems(result.items);
      setReadError((result.errors ?? []).join("\n"));
    })
    .catch((error) => { setReadError(String(error)); setItems([]); });
  useEffect(() => {
    load();
  }, []);

  const toggle = async (it: any) => {
    setBusy(it.scope + it.name);
    setErr("");
    try {
      await api.startupToggle(it.scope, it.name, !it.enabled);
      await load();
    } catch (e: any) {
      setErr(String(e));
    } finally {
      setBusy(null);
    }
  };

  const enabled = (items ?? []).filter((i) => i.enabled).length;

  return (
    <>
      <h1 className="page-title">{t("startupTitle")}</h1>
      <div className="page-sub">{t("startupSub")}</div>

      {!items && <><Spinner /> <span className="muted">{t("startupLoading")}</span></>}
      <ErrorBanner msg={engineText(readError, lang)} onRetry={busy ? undefined : () => { setItems(null); setReadError(""); void load(); }} />
      {err && <div style={{ color: "var(--red)", marginBottom: 10, whiteSpace: "pre-line" }}>{engineText(err, lang)}</div>}

      {items && (
        <Card title={`${readError ? "—" : items.length} ${t("startupEntries")} · ${readError ? "—" : enabled} ${t("active")}`}>
          <table className="tbl">
            <thead>
              <tr>
                <th scope="col">{t("startupProgram")}</th>
                <th scope="col">{t("startupCommand")}</th>
                <th scope="col">{t("startupSource")}</th>
                <th scope="col">{t("status")}</th>
              </tr>
            </thead>
            <tbody>
              {items.map((it) => {
                const needsAdmin = it.scope.startsWith("hklm") || it.scope === "folder_common";
                return (
                  <tr key={JSON.stringify([it.scope, it.name])} data-focus-id={JSON.stringify([it.scope, it.name])} style={{ opacity: it.enabled ? 1 : 0.55 }}>
                    <td style={{ fontWeight: 600 }}>{it.label ?? it.name}</td>
                    <td className="mono muted" style={{ maxWidth: 420, wordBreak: "break-all", fontSize: 11 }}>
                      {it.command}
                      {it.scope === "copilot_startup_task" && <div>{t("startupCopilotHint")}</div>}
                    </td>
                    <td className="muted" style={{ whiteSpace: "nowrap" }}>
                      {SCOPE_LABEL[it.scope] ?? it.scope}
                      {needsAdmin && <Badge cls="st-unknown"> admin</Badge>}
                    </td>
                    <td style={{ width: 70 }}>
                      {it.unknown ? t("startupUnknownState") : <Switch
                        on={it.enabled}
                        label={it.label ?? it.name}
                        busy={busy === it.scope + it.name}
                        disabled={busy !== null || it.locked || (needsAdmin && !admin)}
                        onChange={() => toggle(it)}
                      />}
                      {it.locked && !it.unknown && <small>{t("startupPolicy")}</small>}
                    </td>
                  </tr>
                );
              })}
              {!readError && items.length === 0 && (
                <tr><td colSpan={4} className="muted">{t("startupEmpty")}</td></tr>
              )}
            </tbody>
          </table>
          <div className="muted mt" style={{ fontSize: 12 }}>
            {t("startupTip")}
          </div>
        </Card>
      )}
    </>
  );
}
