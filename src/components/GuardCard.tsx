import React, { useEffect, useState } from "react";
import { api } from "../api";
import { useLang } from "../i18n";
import type { GuardFinding, GuardReport, RecoverySetting } from "../lib/diagnosticTypes";
import { engineText } from "../lib/engineText";
import { guardDe, guardEn } from "../locales/changes";
import { localeOf } from "../locales";
import { BLOAT_PACKAGES } from "../pages/Debloater";
import { localizeJournalName } from "../localize";
import { Badge, Card, Spinner } from "./ui";

const key = (f: GuardFinding) => "guard.ignore." + JSON.stringify([f.id, f.current]);

type Props = {
  go: (id: string, target?: string) => void;
  blocked: boolean;
  run: (work: () => Promise<void>) => void;
};

export default function GuardCard({ go, blocked, run }: Props) {
  const { t, lang } = useLang();
  const copy = lang === "de" ? guardDe : { ...guardEn, ...localeOf(lang)?.guard };
  const [report, setReport] = useState<GuardReport>();
  const [ignored, setIgnored] = useState<GuardFinding[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    void api.guardScan().then(result => {
      if (!active) return;
      setIgnored(result.findings.filter(f => {
        try { return !!localStorage.getItem(key(f)); } catch { return false; }
      }));
      setReport(result);
    }).catch(e => { if (active) setError(String(e)); });
    return () => { active = false; };
  }, []);

  const ignore = (f: GuardFinding) => {
    try {
      localStorage.setItem(key(f), "1");
      setIgnored(old => [...old, f]);
    } catch { setError(copy.saved); }
  };

  const showIgnored = () => {
    try {
      ignored.forEach(f => localStorage.removeItem(key(f)));
      setIgnored([]);
      setError("");
    } catch { setError(copy.saved); }
  };

  const again = (f: GuardFinding) => run(async () => {
    try { await api.guardAgain(f.id, f.current); }
    catch (e) { throw String(e) === guardEn.stale ? copy.stale : engineText(String(e), lang); }
  });

  const value = (s: RecoverySetting | null) => {
    if (!s || s.value === null) return copy.missing;
    if (s.kind === "Task") return t(s.value ? "wcOn" : "wcOff");
    if (s.kind === "Service") {
      switch (s.value) {
        case "Automatic": case "Manual": case "AutomaticDelayedStart": case "Disabled": return copy[s.value];
        default: return s.value;
      }
    }
    return typeof s.value.v === "object" ? JSON.stringify(s.value.v) : String(s.value.v);
  };
  const focus = (f: GuardFinding) => {
    if (f.status === "returned") return undefined;
    if (f.tool === "services") return f.detail;
    const id = f.tweak.replace(/^[^:]+:/, "");
    if (f.tool === "startup") {
      const cut = id.indexOf(":");
      return JSON.stringify([id.slice(0, cut), id.slice(cut + 1)]);
    }
    if (f.tool === "schedtasks") {
      const cut = id.lastIndexOf("\\") + 1;
      return JSON.stringify([id.slice(0, cut), id.slice(cut)]);
    }
    return id;
  };
  const failed = [...new Set(report?.unreadable.map(f => localizeJournalName(f.name, t, lang, f.tweak)))];
  if (report?.appError) failed.push(copy.apps);

  return <Card title={copy.title} style={{ marginBottom: 14 }}>
    {!report && !error && <Spinner />}
    {error && <div role="alert">{copy.unreadable} · {engineText(error, lang)}</div>}
    {!!failed.length && <div className="warn-banner">{copy.unreadable} · {failed.join(", ")}</div>}
    {report && !failed.length && !report.findings.length && <span>{copy.empty} </span>}
    {ignored.length > 0 && <div className="row">
      <span>{lang === "de" ? "Ignoriert" : "Ignored"}: {ignored.length}</span>
      <button className="btn small ghost" disabled={blocked} onClick={showIgnored}>
        {lang === "de" ? "Wieder anzeigen" : "Show again"}
      </button>
    </div>}
    {report?.findings.filter(f => !ignored.includes(f)).map(f => {
      const app = f.status === "returned";
      const label = app && BLOAT_PACKAGES.find(pkg => pkg.name === f.name)?.displayKey;
      const title = app ? (label ? t(label) : f.name) : localizeJournalName(f.name, t, lang, f.tweak);
      const target = app ? t("wcRemoved") : value(f.target);
      const now = app ? (f.current[0] ? t("wcInstalled") : copy.provisioned)
        : f.status === "missing" ? copy.missing : value(f.current);
      return <div key={f.id} className="finding-row">
        <div className="finding-copy" style={{ flex: 1, overflowWrap: "anywhere" }}>
          <b style={{ whiteSpace: "normal" }}>{title} <Badge cls="risk-Medium">{copy[f.status]}</Badge></b>
          <span>{!app && f.detail && !title.includes(f.detail) && f.detail + " · "}
            {copy.target} {target} · {copy.current} {now}</span>
        </div>
        {f.action
          ? <button className="btn small" disabled={blocked} onClick={() => again(f)}>{copy.again}</button>
          : <button className="btn small ghost" disabled={blocked}
              onClick={() => go(f.tool, focus(f))}>
              {app ? t("navDebloater") : copy.open}</button>}
        <button className="btn small ghost" disabled={blocked} onClick={() => ignore(f)}>{copy.ignore}</button>
      </div>;
    })}
    <small className="muted">{copy.coverage}</small>
  </Card>;
}
