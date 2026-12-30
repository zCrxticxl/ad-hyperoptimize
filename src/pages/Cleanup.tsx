import React, { useEffect, useState } from "react";
import { api, fmtAge, fmtBytes } from "../api";
import { useSelectionConfirmation } from "../hooks/useSelectionConfirmation";
import { Card, ErrorBanner, Spinner, ActionBtn } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";

/** Categories under %WINDIR% / ProgramData: deleting there needs admin. */
const ADMIN_CATS = new Set(["win_temp", "wu_cache", "crash_dumps", "steam_shader", "amd_setup"]);

export default function Cleanup({ admin }: { admin: boolean }) {
  const { t, lang } = useLang();
  const [cats, setCats] = useState<any[] | null>(null);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [result, setResult] = useState<any | null>(null);
  const [confirm, setConfirm] = useSelectionConfirmation<boolean>(sel, false);
  const [err, setErr] = useState("");
  const [meta, setMeta] = useState<{ time: string; fromCache: boolean } | null>(null);
  const [scanning, setScanning] = useState(false);

  const latestScan = React.useRef(0);
  const [scanError, setScanError] = useState("");
  const scan = (force: boolean, keepResult = false) => {
    const id = ++latestScan.current;
    setScanning(true);
    setScanError("");
    setSel(new Set());
    setCats(null);
    if (!keepResult) setResult(null);
    setErr("");
    api.scanCleanup(force).then((env) => {
      if (id !== latestScan.current) return;
      if (!Array.isArray(env?.data)) throw new Error(env?.error || env?.data?.error || t("readFailed"));
      setCats(env.data);
      setMeta({ time: env.time, fromCache: !!env.fromCache });
    }).catch(e => { if (id === latestScan.current) setScanError(String(e) || t("readFailed")); })
      .finally(() => { if (id === latestScan.current) setScanning(false); });
  };
  useEffect(() => scan(false), []);
  const locked = (id: string) => !admin && ADMIN_CATS.has(id);

  const toggle = (id: string) =>
    setSel((s) => {
      const n = new Set(s);
      n.has(id) ? n.delete(id) : n.add(id);
      return n;
    });

  const adminBytes = (cats ?? []).reduce((sum, c) => sum + (locked(c.id) ? c.bytes : 0), 0);
  const selectedBytes = (cats ?? []).filter((c) => sel.has(c.id)).reduce((a, c) => a + c.bytes, 0);

  return (
    <>
      <h1 className="page-title">{t("cleanupTitle")}</h1>
      <div className="page-sub">
        {t("cleanupSub")}
      </div>

      <ErrorBanner msg={scanError} onRetry={() => scan(true)} />
      {scanning && <><Spinner /> <span className="muted">{t("cleanupScanning")}</span></>}
      {meta && cats && (
        <div className="muted" style={{ fontSize: 12, marginBottom: 8 }}>
          {t("dataAsOf").replace("{age}", fmtAge(meta.time, lang))}{meta.fromCache ? ` (${t("fromCacheTag")})` : ""}
        </div>
      )}
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}
      <Card title={lang==="de"?"Cookies und Browserverlauf":"Cookies and browsing history"}>
        <p className="muted">{lang==="de"?"Wähle Zeitraum und Datenarten im jeweiligen Browser. Firefox: unter Datenschutz auf „Chronik löschen“ klicken. Cookies zu löschen kann dich von Websites abmelden.":"Choose a time range and data types in the browser. In Firefox Privacy settings choose Clear History. Clearing cookies can sign you out of websites."}</p>
        <div className="row" style={{flexWrap:"wrap",gap:6}}>{["Chrome","Edge","Firefox","Brave"].map(name=><button className="btn small ghost" key={name}
          onClick={()=>{setErr("");void api.toolPage(name.toLowerCase()).catch(e=>setErr(String(e)));}}>{name} ↗</button>)}</div>
      </Card>

      {cats && (
        <Card title={`${t("cleanupReclaimable")}: ${fmtBytes(cats.reduce((a, c) => a + c.bytes, 0) - adminBytes)}`}>
          {adminBytes > 0 && <p className="muted">{t("cleanupAdminCat")}: {fmtBytes(adminBytes)}</p>}
          <table className="tbl">
            <thead>
              <tr><th scope="col"></th><th scope="col">{t("cleanupColCategory")}</th><th scope="col">{t("cleanupColFiles")}</th><th scope="col">{t("cleanupColSize")}</th><th scope="col">{t("cleanupColNotes")}</th></tr>
            </thead>
            <tbody>
              {cats.map((c) => (
                <tr key={c.id}>
                  <td><input type="checkbox" checked={sel.has(c.id)} disabled={locked(c.id) || !!c.error} onChange={() => toggle(c.id)} aria-label={engineText(c.name, lang)} /></td>
                  <td>{engineText(c.name, lang)}{locked(c.id) && <span className="muted" style={{ fontSize: 11 }}> · {t("cleanupAdminCat")}</span>}</td>
                  <td>{c.fileCount}</td>
                  <td>{fmtBytes(c.bytes)}</td>
                  <td className="muted" style={{ maxWidth: 380 }}>{c.error === "user_temp_refused" ? t("cleanupTempRefused") : c.error ? `${t("readFailed")} ${c.error}` : engineText(c.note, lang)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <div className="row mt">
            {!confirm ? (
              <button className="btn" disabled={sel.size === 0} onClick={() => setConfirm(true)}>
                {t("cleanupCleanSelected")} ({fmtBytes(selectedBytes)})…
              </button>
            ) : (
              <>
                <span style={{ color: "var(--yellow)" }}>
                  {t("cleanupDeletePrefix")} {fmtBytes(selectedBytes)} {t("cleanupDeleteAcross")} {sel.size} {sel.size === 1 ? t("cleanupCategory") : t("cleanupCategories")}? {t("cleanupInUseSkipped")}{sel.has("recycle_bin") && <b> {t("cleanupRecycleConfirm")}</b>}
                </span>
                <ActionBtn
                  label={t("cleanupConfirmDelete")}
                  className="btn danger"
                  onRun={async () => {
                    if (!sel.size || [...sel].some(locked)) return;
                    const r = await api.runCleanup([...sel]);
                    setResult(r);
                    setConfirm(false);
                    setSel(new Set());
                    scan(true, true);
                  }}
                />
                <button className="btn ghost" onClick={() => setConfirm(false)}>{t("cancel")}</button>
              </>
            )}
            <button className="btn ghost" disabled={scanning} onClick={() => scan(true)}>{scanning ? <Spinner /> : t("cleanupRescan")}</button>
          </div>
        </Card>
      )}
      <ErrorBanner msg={(result?.errors ?? []).map((e: string) => e === "user_temp_refused" ? t("cleanupTempRefused") : e).join("\n")} />
      {result && (!result.errors?.length || result.deleted > 0) && (
        <div className="mt" style={{ color: "var(--green)" }}>
          ✔ {t("cleanupFreed")} {fmtBytes(result.freedBytes)} · {result.deleted} {t("cleanupFilesDeleted")} · {result.skippedInUse} {t("cleanupInUseFilesSkipped")}
        </div>
      )}
    </>
  );
}
