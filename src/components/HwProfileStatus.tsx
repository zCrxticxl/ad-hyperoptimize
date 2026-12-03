import React from "react";
import { useHwProfileState } from "../hooks/useHwProfile";
import { TKey, useLang } from "../i18n";

export function HwProfileStatus() {
  const { profile, loading, error, updatedAt, refresh } = useHwProfileState();
  const { t, lang } = useLang();
  return (
    <div style={{ marginBottom: 10 }}>
      <div className="row" style={{ gap: 10, flexWrap: "wrap" }}>
        <button className="btn small ghost" disabled={loading} onClick={() => void refresh()}>
          {t(loading ? "hwProfileScanning" : "hwProfileRefresh")}
        </button>
        {updatedAt != null && <span className="muted" style={{ fontSize: 12 }}>
          {t("hwProfileUpdated")}: {new Date(updatedAt).toLocaleTimeString(lang)}
        </span>}
      </div>
      {loading && <div role="status" className="muted">{t("hwProfileScanning")}</div>}
      {error && <div role="alert" style={{ color: "var(--orange)", fontSize: 12 }}>
        {t(profile ? "hwProfileStale" : "hwProfileFailed")} {error}
      </div>}
      {!!profile?.diagnostics?.length && <div style={{ fontSize: 12, marginTop: 6 }}>
        {profile.diagnostics.map((item, index) => <div key={`${item.component}:${item.source}:${index}`} style={{ marginTop: 4 }}>
          <span>{t(`hwDiagComponent_${item.component}` as TKey)}: {t(`hwDiagReason_${item.reason}` as TKey)}</span>
          {(item.detail || item.source) && <details className="muted">
            <summary>{t("hwDiagDetails")}</summary>
            {item.source && <div>{item.source}</div>}
            {item.detail && <div style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{item.detail}</div>}
          </details>}
        </div>)}
      </div>}
    </div>
  );
}
