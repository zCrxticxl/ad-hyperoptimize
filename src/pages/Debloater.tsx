import React, { useEffect, useState } from "react";
import { api } from "../api";
import { useSelectionConfirmation } from "../hooks/useSelectionConfirmation";
import { Spinner, Switch } from "../components/ui";
import { HwWarnings } from "../components/HwWarnings";
import { useLang, TKey } from "../i18n";
import { localizeCatalog } from "../localize";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

export const BLOAT_PACKAGES: { name: string; displayKey: TKey; cat: string }[] = [
  { name: "Microsoft.BingNews",                     displayKey: "debloatPkgBingNews",        cat: "Microsoft" },
  { name: "Microsoft.BingWeather",                  displayKey: "debloatPkgBingWeather",     cat: "Microsoft" },
  { name: "Microsoft.BingFinance",                  displayKey: "debloatPkgBingFinance",     cat: "Microsoft" },
  { name: "Microsoft.BingSports",                   displayKey: "debloatPkgBingSports",      cat: "Microsoft" },
  { name: "Microsoft.MicrosoftSolitaireCollection", displayKey: "debloatPkgSolitaire",       cat: "Microsoft" },
  { name: "Microsoft.MixedReality.Portal",          displayKey: "debloatPkgMixedReality",    cat: "Microsoft" },
  { name: "Microsoft.People",                       displayKey: "debloatPkgPeople",          cat: "Microsoft" },
  { name: "Microsoft.SkypeApp",                     displayKey: "debloatPkgSkype",           cat: "Microsoft" },
  { name: "Microsoft.Teams",                        displayKey: "debloatPkgTeams",           cat: "Microsoft" },
  { name: "MSTeams",                                displayKey: "debloatPkgNewTeams",        cat: "Microsoft" },
  { name: "Microsoft.ZuneMusic",                    displayKey: "debloatPkgGrooveMusic",     cat: "Microsoft" },
  { name: "Microsoft.ZuneVideo",                    displayKey: "debloatPkgMoviesTv",        cat: "Microsoft" },
  { name: "Microsoft.GetHelp",                      displayKey: "debloatPkgGetHelp",         cat: "Microsoft" },
  { name: "Microsoft.Getstarted",                   displayKey: "debloatPkgGetStarted",      cat: "Microsoft" },
  { name: "Microsoft.Microsoft3DViewer",            displayKey: "debloatPkg3dViewer",        cat: "Microsoft" },
  { name: "Clipchamp.Clipchamp",                    displayKey: "debloatPkgClipchamp",       cat: "Microsoft" },
  { name: "Microsoft.WindowsFeedbackHub",           displayKey: "debloatPkgFeedbackHub",     cat: "Microsoft" },
  { name: "Microsoft.Windows.DevHome",              displayKey: "debloatPkgDevHome",         cat: "Microsoft" },
  { name: "Microsoft.OutlookForWindows",            displayKey: "debloatPkgNewOutlook",      cat: "Microsoft" },
  { name: "Microsoft.PowerAutomateDesktop",         displayKey: "debloatPkgPowerAutomate",   cat: "Microsoft" },
  { name: "Microsoft.Todos",                        displayKey: "debloatPkgTodo",            cat: "Microsoft" },
  { name: "Microsoft.BingSearch",                   displayKey: "debloatPkgBingSearch",      cat: "Microsoft" },
  { name: "Microsoft.YourPhone",                    displayKey: "debloatPkgPhoneLink",       cat: "Microsoft" },
  { name: "Microsoft.MicrosoftStickyNotes",         displayKey: "debloatPkgStickyNotes",     cat: "Microsoft" },
  { name: "MicrosoftCorporationII.QuickAssist",     displayKey: "debloatPkgQuickAssist",     cat: "Microsoft" },
  { name: "Microsoft.Copilot",                      displayKey: "debloatPkgCopilot",         cat: "Microsoft" },
  { name: "Microsoft.MicrosoftOfficeHub",           displayKey: "debloatPkgM365Copilot",     cat: "Microsoft" },
  { name: "MicrosoftWindows.Client.WebExperience",  displayKey: "debloatPkgWidgets",         cat: "Microsoft" },
  { name: "Microsoft.XboxApp",                      displayKey: "debloatPkgXboxOld",         cat: "Xbox"      },
  { name: "Microsoft.XboxGameOverlay",              displayKey: "debloatPkgXboxGameOverlay", cat: "Xbox"      },
  { name: "Microsoft.XboxGamingOverlay",            displayKey: "debloatPkgXboxGamingOverlay", cat: "Xbox"      },
  { name: "Microsoft.XboxIdentityProvider",         displayKey: "debloatPkgXboxIdentity",    cat: "Xbox"      },
  { name: "king.com.CandyCrushSaga",                displayKey: "debloatPkgCandyCrushSaga",  cat: "3rd Party" },
  { name: "king.com.CandyCrushFriends",             displayKey: "debloatPkgCandyCrushFriends", cat: "3rd Party" },
  { name: "BytedancePte.Ltd.TikTok",                displayKey: "debloatPkgTikTok",          cat: "3rd Party" },
  { name: "SpotifyAB.SpotifyMusic",                 displayKey: "debloatPkgSpotify",         cat: "3rd Party" },
  { name: "Disney.37853D22215E2",                   displayKey: "debloatPkgDisneyPlus",      cat: "3rd Party" },
  { name: "AmazonVideo.PrimeVideo",                 displayKey: "debloatPkgPrimeVideo",      cat: "3rd Party" },
];

const RECOMMENDED_BLOAT = [
  "Microsoft.BingNews","Microsoft.BingWeather","Microsoft.BingFinance",
  "Microsoft.BingSports","Microsoft.MicrosoftSolitaireCollection",
  "Microsoft.MixedReality.Portal","Microsoft.People","Microsoft.SkypeApp",
  "Microsoft.Microsoft3DViewer","Microsoft.Getstarted",
  "king.com.CandyCrushSaga","king.com.CandyCrushFriends","BytedancePte.Ltd.TikTok",
  "Clipchamp.Clipchamp","Microsoft.WindowsFeedbackHub","Microsoft.Windows.DevHome",
];

type PageRef = { page: "privacy" | "optimize"; id: string };
type Tweak = {
  unreadable?: boolean;
  id: string; name: string; desc: string; cat: string; applied: boolean;
  related?: PageRef | null;
  // Withdrawn tweaks only: listed while the Debloater holds their captured state.
  reason?: string; movedTo?: PageRef | null;
};
type OptionalApp = { Name: string; PackageFullName: string | null; provisioned: boolean; recommended?: boolean };

/** PowerShell appends the script position and error class to its message; the
 * activity log keeps the full text. */
const shortError = (e: unknown) => String(e).split(/\r?\n[^\n]*:\s*\d+[^\n]*:\s*\d+\s*\r?\n\+/)[0].replace(/\s+/g, " ").trim();

function ProgressBar({ done, total }: { done: number; total: number }) {
  const pct = total ? Math.round((done / total) * 100) : 0;
  const color = pct === 100 ? "var(--green)" : pct > 50 ? "var(--yellow)" : "var(--accent)";
  return (
    <div style={{ background: "var(--bg2)", borderRadius: 6, height: 8, overflow: "hidden", marginBottom: 4 }}>
      <div style={{ width: `${pct}%`, height: "100%", background: color, borderRadius: 6, transition: "width 0.4s" }} />
    </div>
  );
}

export default function Debloater({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const [tweaks, setTweaks]       = useState<Tweak[]>([]);
  const [withdrawn, setWithdrawn] = useState<Tweak[]>([]);
  const [loading, setLoading]     = useState(true);
  const [err, setErr]             = useState("");
  const [busy, setBusy]           = useState<Record<string, boolean>>({});
  const [log, setLog]             = useState<{ msg: string; ok: boolean } | null>(null);
  const [applyingAll, setApplyingAll] = useState(false);
  const [selBloat, setSelBloat]   = useState<Set<string>>(new Set());
  const [uwpApps, setUwpApps] = useState<OptionalApp[]>([]);
  const [uwpLoading, setUwpLoading] = useState(true);
  const [uwpError, setUwpError] = useState("");
  const [removingBloat, setRemovingBloat] = useState(false);
  const [confirmRemove, setConfirmRemove] = useSelectionConfirmation<boolean>(selBloat, false);
  const [bloatResult, setBloatResult] = useState<{ removed: number; failed: { label: string; detail: string }[] } | null>(null);
  useFeatureFocus(focusId, !loading);

  useEffect(() => {
    refresh();
    refreshUwp();
  }, []);

  const latestScan = React.useRef(0);
  const refreshUwp = () => {
    const id = ++latestScan.current;
    setSelBloat(new Set());
    setUwpApps([]);
    setUwpLoading(true);
    setUwpError("");
    api.debloaterUwpList()
      .then(d => {
        if (d?.error) throw new Error(String(d.error));
        if (id === latestScan.current) setUwpApps(d?.apps ?? []);
      })
      .catch(e => { if (id === latestScan.current) setUwpError(String(e)); })
      .finally(() => { if (id === latestScan.current) setUwpLoading(false); });
  };

  const refresh = () => {
    setLoading(true);
    setErr("");
    api.debloaterTweaksList()
      .then(d => {
        if (d?.error || !Array.isArray(d?.tweaks)) throw new Error(d?.error || t("readFailed"));
        const loc = (tw: Tweak): Tweak => {
          const l = localizeCatalog("debloater", tw.id, tw.name, tw.desc, lang);
          return { ...tw, name: l.name, desc: l.description };
        };
        setTweaks((d?.tweaks ?? []).map(loc));
        setWithdrawn((d?.withdrawn ?? []).map(loc));
      })
      .catch(e => { setTweaks([]); setWithdrawn([]); setErr(String(e)); })
      .finally(() => setLoading(false));
  };

  const applied   = tweaks.filter(t => t.applied).length;
  const unapplied = tweaks.filter(t => !t.applied && !t.unreadable);

  // Localized text for an id; the backend text is the fallback for unknown ids.
  const textFor = (prefix: string, id: string, fallback = "") => {
    const key = `${prefix}${id}`;
    const text = t(key as TKey);
    return text === key ? fallback : text;
  };

  const requireAdmin = () => {
    if (!admin) { setLog({ msg: t("debloatAdminRequiredMsg"), ok: false }); return false; }
    return true;
  };

  const toggle = async (t: Tweak) => {
    if (!requireAdmin()) return;
    setBusy(p => ({ ...p, [t.id]: true }));
    try {
      const msg = t.applied ? await api.debloaterTweakRevert(t.id) : await api.debloaterTweakApply(t.id);
      setLog({ msg, ok: true });
    } catch (e: any) { setLog({ msg: String(e), ok: false }); }
    finally {
      setBusy(p => ({ ...p, [t.id]: false }));
      refresh(); // re-read the real backend state (not just optimistic)
    }
  };

  const applySection = async (ids: string[]) => {
    if (!requireAdmin()) return;
    setApplyingAll(true);
    let applied = 0, failed = 0;
    const errors: string[] = [];
    for (const id of ids) {
      const tw = tweaks.find(tw => tw.id === id && !tw.applied && !tw.unreadable);
      if (!tw) continue;
      try { await api.debloaterTweakApply(tw.id); applied++; }
      catch (e) { failed++; errors.push(`${tw.name}: ${shortError(e)}`); }
    }
    setApplyingAll(false);
    refresh();
    if (failed > 0) {
      setLog({ msg: `${applied} ${t("debloatTweaksWord")} ${t("debloatSectionApplied")}, ${failed} ${t("debloatSkipped")}:\n${errors.join("\n")}`, ok: false });
    } else {
      setLog({ msg: t("debloatSectionApplied"), ok: true });
    }
  };

  const applyAll = async () => {
    if (!requireAdmin()) return;
    if (!window.confirm(t("debloatApplyAllConfirm").replace("{n}", String(unapplied.length)))) return;
    setApplyingAll(true); setLog(null);
    let n = 0, failed = 0;
    const errors: string[] = [];
    for (const tw of unapplied) {
      try { await api.debloaterTweakApply(tw.id); n++; }
      catch (e) { failed++; errors.push(`${tw.name}: ${shortError(e)}`); }
    }
    setApplyingAll(false);
    refresh();
    if (failed > 0) {
      setLog({ msg: `${t("debloatAppliedN")} ${n} ${n !== 1 ? t("debloatTweaksWord") : t("debloatTweakWord")}, ${failed} ${t("debloatSkipped")}:\n${errors.join("\n")}\n${t("debloatRestartRecommended")}`, ok: false });
    } else {
      setLog({ msg: `${t("debloatAppliedN")} ${n} ${n !== 1 ? t("debloatTweaksWord") : t("debloatTweakWord")}. ${t("debloatRestartRecommended")}`, ok: true });
    }
  };

  // Installed packages target all existing accounts. The current-account fallback is a partial failure.
  const scope = (app: OptionalApp) => app.provisioned
    ? (app.PackageFullName ? "debloatBoth" : "debloatNew")
    : "debloatExisting";
  const availableBloat = BLOAT_PACKAGES.flatMap(b => {
    const app = uwpApps.find(a => a.Name === b.name);
    return app && (app.PackageFullName || app.provisioned) ? [{ ...b, app }] : [];
  });
  const selectedApps = availableBloat.filter(b => selBloat.has(b.name)).map(b => b.app);
  const removeBloat = async () => {
    if (!confirmRemove || !requireAdmin()) return;
    setRemovingBloat(true); setBloatResult(null); setConfirmRemove(false);
    let removed = 0;
    const failed: { label: string; detail: string }[] = [];
    for (const app of selectedApps) {
      const name = app.Name;
      // Separate steps: a partial UWP removal (current user only) must not
      // skip removing the provisioned copy, or the app returns for new users.
      const stepErrors: string[] = [];
      if (app.PackageFullName) {
        try { await api.debloaterRemoveUwp(app.PackageFullName); } catch (e) { stepErrors.push(shortError(e)); }
      }
      if (app.provisioned) {
        try { await api.debloaterRemoveProvisioned(name); } catch (e) { stepErrors.push(shortError(e)); }
      }
      const label = BLOAT_PACKAGES.find(b => b.name === name)?.displayKey;
      if (stepErrors.length) failed.push({ label: label ? t(label) : name, detail: stepErrors.join(" / ") });
      else removed++;
    }
    setRemovingBloat(false);
    refreshUwp();
    setBloatResult({ removed, failed });
  };

  // The backend's per-app verdict wins; the static list is only a fallback.
  const isRecommended = (name: string) => {
    const flag = uwpApps.find(a => a.Name === name)?.recommended;
    return typeof flag === "boolean" ? flag : RECOMMENDED_BLOAT.includes(name);
  };
  const CAT_ORDER = ["Telemetry", "Ads & Clutter", "Privacy", "Gaming"];
  const byCategory = tweaks.reduce<Record<string, Tweak[]>>((acc, t) => { (acc[t.cat] ??= []).push(t); return acc; }, {});
  const sortedCategories = CAT_ORDER.filter(c => byCategory[c]).concat(Object.keys(byCategory).filter(c => !CAT_ORDER.includes(c)));
  const CAT_ICON: Record<string, string> = { Telemetry: "📡", "Ads & Clutter": "📢", Privacy: "🔒", Gaming: "🎮" };
  const CAT_RECOMMENDED: Record<string, boolean> = { Telemetry: true, "Ads & Clutter": true, Privacy: true, Gaming: false };
  const CAT_LABEL: Record<string, string> = { Telemetry: t("debloatCatTelemetry"), "Ads & Clutter": t("debloatCatAdsClutter"), Privacy: t("debloatCatPrivacy"), Gaming: t("debloatCatGaming") };
  const GRP_LABEL: Record<string, string> = { "3rd Party": t("debloatGrp3rdParty"), Microsoft: t("debloatGrpMicrosoft"), Xbox: t("debloatGrpXbox") };

  return (
    <>
      <h1 className="page-title">🚀 {t("debloatTitle")}</h1>
      {err && <div style={{ color: "var(--red)", marginBottom: 10, fontSize: 13 }}>⚠ {err}</div>}
      <div className="page-sub">
        {t("debloatSub")}
        {!admin && <span style={{ color: "var(--orange)" }}> · {t("debloatAdminRequired")}</span>}
      </div>

      <HwWarnings page="debloater" />

      {/* Hero */}
      <div style={{ background: "var(--bg2)", border: "1px solid var(--border)", borderRadius: 10, padding: "18px 20px", marginBottom: 18 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 16, marginBottom: 10 }}>
          <div style={{ flex: 1 }}>
            <div style={{ fontWeight: 700, fontSize: 15, marginBottom: 6 }}>
              {loading ? t("debloatScanningSystem") : applied === tweaks.length && tweaks.length > 0
                ? `✅ ${t("debloatAllApplied")}`
                : `${applied} / ${tweaks.length} ${t("debloatTweaksApplied")}`}
            </div>
            {!loading && <ProgressBar done={applied} total={tweaks.length} />}
            <div className="muted" style={{ fontSize: 11 }}>
              {unapplied.length > 0 ? `${unapplied.length} ${t("debloatRemaining")}` : tweaks.length > 0 ? t("debloatNothingLeft") : ""}
            </div>
          </div>
          {!loading && unapplied.length > 0 && (
            <button className="btn" style={{ minWidth: 200, fontSize: 14, padding: "10px 18px" }} onClick={applyAll} disabled={applyingAll || !admin}>
              {applyingAll ? <><Spinner /> {t("debloatApplying")}</> : `⚡ ${t("debloatApplyAllBtn")} (${unapplied.length})`}
            </button>
          )}
        </div>
        {log && (
          <div style={{ fontSize: 12, padding: "6px 10px", borderRadius: 6, whiteSpace: "pre-line", background: log.ok ? "rgba(0,200,80,0.08)" : "rgba(255,60,60,0.08)", color: log.ok ? "var(--green)" : "var(--red)", border: `1px solid ${log.ok ? "var(--green)" : "var(--red)"}` }}>
            {log.msg}
          </div>
        )}
      </div>

      {loading && <div style={{ display: "flex", gap: 10, alignItems: "center" }}><Spinner /><span className="muted">{t("debloatScanningEllipsis")}</span></div>}

      {/* Tweak sections */}
      {!loading && sortedCategories.map(cat => {
        const items = byCategory[cat];
        if (!items) return null;
        const catUnapplied = items.filter(t => !t.applied && !t.unreadable).map(t => t.id);
        const allDone = items.every(t => t.applied);
        const isRecommended = CAT_RECOMMENDED[cat] ?? false;
        return (
          <div key={cat} style={{ marginBottom: 20 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 10, marginBottom: 8 }}>
              <span style={{ fontSize: 11, fontWeight: 700, textTransform: "uppercase", letterSpacing: "0.07em", color: "var(--muted)" }}>
                {CAT_ICON[cat] ?? "⚙"} {CAT_LABEL[cat] ?? cat}
              </span>
              {isRecommended && <span style={{ fontSize: 10, color: "var(--green)", background: "rgba(0,200,80,0.1)", padding: "1px 6px", borderRadius: 8, fontWeight: 700 }}>{t("debloatRecommended")}</span>}
              <div style={{ flex: 1, borderBottom: "1px solid var(--border)" }} />
              {allDone
                ? <span style={{ fontSize: 11, color: "var(--green)" }}>✓ {t("debloatAllAppliedShort")}</span>
                : catUnapplied.length > 0 && <button className="btn small ghost" style={{ fontSize: 11 }} onClick={() => applySection(catUnapplied)} disabled={applyingAll || !admin}>{t("debloatApplySection")} →</button>}
            </div>
            {items.map(tw => (
              <div key={tw.id} data-focus-id={tw.id} style={{ display: "flex", alignItems: "center", gap: 12, padding: "8px 0", borderBottom: "1px solid var(--border)", opacity: busy[tw.id] ? 0.7 : 1 }}>
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 600, fontSize: 13 }}>{tw.name}</div>
                  <div className="muted" style={{ fontSize: 11 }}>{tw.desc}</div>
                  {tw.unreadable && <div style={{ fontSize: 11, color: "var(--yellow)" }}>{t("readFailed")}</div>}
                  {tw.related && (
                    <div className="muted" style={{ fontSize: 11, marginTop: 2 }}>
                      {t("wdRelated")} {t(`wdPage_${tw.related.page}` as TKey)}. {textFor("wdRelated_", tw.id)}
                    </div>
                  )}
                </div>
                <Switch
                  on={tw.applied}
                  label={tw.name}
                  busy={!!busy[tw.id]}
                  disabled={!admin || applyingAll || (tw.unreadable && !tw.applied)}
                  onChange={() => toggle(tw)}
                />
              </div>
            ))}
          </div>
        );
      })}

      {/* Withdrawn tweaks: reset only, they disappear once reset */}
      {!loading && withdrawn.length > 0 && (
        <div style={{ marginBottom: 20 }}>
          <div style={{ display: "flex", alignItems: "center", gap: 10, marginBottom: 8 }}>
            <span style={{ fontSize: 11, fontWeight: 700, textTransform: "uppercase", letterSpacing: "0.07em", color: "var(--muted)" }}>
              ⏏ {t("wdTitle")} ({withdrawn.length})
            </span>
            <div style={{ flex: 1, borderBottom: "1px solid var(--border)" }} />
          </div>
          <div className="muted" style={{ fontSize: 12, marginBottom: 8 }}>{t("wdDebloatHint")}</div>
          {withdrawn.map(tw => (
            <div key={tw.id} data-focus-id={tw.id} style={{ display: "flex", alignItems: "center", gap: 12, padding: "8px 0", borderBottom: "1px solid var(--border)", opacity: busy[tw.id] ? 0.7 : 1 }}>
              <div style={{ flex: 1 }}>
                <div style={{ fontWeight: 600, fontSize: 13 }}>{tw.name}</div>
                <div className="muted" style={{ fontSize: 11 }}>{textFor("wdReason_", tw.id, tw.reason)}</div>
                {tw.movedTo && (
                  <div className="muted" style={{ fontSize: 11, marginTop: 2 }}>
                    {t("wdMovedTo")} {t(`wdPage_${tw.movedTo.page}` as TKey)}
                  </div>
                )}
              </div>
              <Switch
                on
                label={tw.name}
                title={t("wdReset")}
                busy={!!busy[tw.id]}
                disabled={!admin || applyingAll}
                onChange={() => toggle(tw)}
              />
            </div>
          ))}
        </div>
      )}

      {/* UWP Bloatware */}
      <div style={{ marginTop: 8 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10, marginBottom: 10 }}>
          <span style={{ fontSize: 11, fontWeight: 700, textTransform: "uppercase", letterSpacing: "0.07em", color: "var(--muted)" }}>🗑 {t("debloatRemoveUwp")}</span>
          <span style={{ fontSize: 10, color: "var(--accent)", background: "rgba(0,140,255,0.1)", padding: "1px 6px", borderRadius: 8 }}>{t("debloatOptional")}</span>
          <div style={{ flex: 1, borderBottom: "1px solid var(--border)" }} />
        </div>
        <div className="muted" style={{ fontSize: 12, marginBottom: 12 }}>{t("debloatPreselectedNote")}</div>
        {uwpLoading && <Spinner />}
        {uwpError && <div style={{ color: "var(--red)", marginBottom: 10 }}>{uwpError}</div>}
        {!uwpLoading && !uwpError && availableBloat.length === 0 && <div className="muted">{t("debloatNothingLeft")}</div>}

        {["3rd Party", "Microsoft", "Xbox"].map(grp => {
          const items = availableBloat.filter(b => b.cat === grp);
          if (!items.length) return null;
          return (
            <div key={grp} style={{ marginBottom: 12 }}>
              <div style={{ fontSize: 11, fontWeight: 700, color: "var(--muted)", marginBottom: 6, textTransform: "uppercase", letterSpacing: "0.07em" }}>{GRP_LABEL[grp] ?? grp}</div>
              <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                {items.map(b => {
                  const checked = selBloat.has(b.name);
                  return (
                    <label key={b.name} style={{ display: "flex", alignItems: "center", gap: 6, padding: "4px 10px", borderRadius: 6, cursor: "pointer", border: `1px solid ${checked ? "var(--accent)" : "var(--border)"}`, background: checked ? "rgba(0,140,255,0.07)" : "var(--bg2)", fontSize: 12, fontWeight: 500, userSelect: "none" }}>
                      <input type="checkbox" checked={checked} onChange={() => setSelBloat(prev => { const n = new Set(prev); n.has(b.name) ? n.delete(b.name) : n.add(b.name); return n; })} style={{ pointerEvents: "none" }} />
                      {t(b.displayKey)} · {t(scope(b.app))}
                    </label>
                  );
                })}
              </div>
            </div>
          );
        })}

        <div style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 12, flexWrap: "wrap" }}>
          {!confirmRemove ? (
            <button className="btn danger" disabled={!selBloat.size || removingBloat || !admin} onClick={() => setConfirmRemove(true)}>
              {removingBloat ? <><Spinner /> {t("debloatRemoving")}</> : `🗑 ${t("debloatRemoveBtn")} (${selBloat.size})`}
            </button>
          ) : (
            <>
              <span style={{ color: "var(--yellow)", fontSize: 13 }}>⚠ {t("debloatConfirmRemove")} ({selBloat.size})
                {(["debloatExisting", "debloatBoth", "debloatNew"] as const).map(key => {
                  const count = selectedApps.filter(app => scope(app) === key).length;
                  return count ? <span key={key} style={{ display: "block" }}>{t(key)}: {count}</span> : null;
                })}
              </span>
              <button className="btn danger" disabled={removingBloat || !admin} onClick={removeBloat}>
                {removingBloat ? <><Spinner /> {t("debloatRemoving")}</> : t("debloatConfirmBtn")}
              </button>
              <button className="btn small ghost" onClick={() => setConfirmRemove(false)} disabled={removingBloat}>{t("cancel")}</button>
            </>
          )}
          <button className="btn small ghost" onClick={() => setSelBloat(new Set(availableBloat.filter(b => isRecommended(b.name)).map(b => b.name)))}>{t("debloatReset")}</button>
          <button className="btn small ghost" onClick={() => setSelBloat(new Set(availableBloat.map(b => b.name)))}>{t("debloatAll")}</button>
          <button className="btn small ghost" onClick={() => setSelBloat(new Set())}>{t("debloatNone")}</button>
        </div>
        {bloatResult && (
          <div role="status" style={{ fontSize: 13, marginTop: 10 }}>
            {bloatResult.removed > 0 && <div style={{ color: "var(--green)" }}>✔ {t("debloatDone").replace("{n}", String(bloatResult.removed))}</div>}
            {bloatResult.failed.length > 0 && (
              <>
                <div style={{ marginTop: 4 }}>{t("debloatNotDone").replace("{names}", bloatResult.failed.map(f => f.label).join(", "))}</div>
                <details className="muted" style={{ fontSize: 12, marginTop: 4 }}>
                  <summary style={{ cursor: "pointer" }}>{t("optDetails")}</summary>
                  {bloatResult.failed.map(f => <div key={f.label}>{f.label}: {f.detail}</div>)}
                </details>
              </>
            )}
          </div>
        )}
      </div>

      <div className="muted" style={{ fontSize: 11, marginTop: 20 }}>
        {t("debloatFooterNote")}
      </div>
    </>
  );
}
