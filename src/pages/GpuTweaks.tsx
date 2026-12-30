import React, { useEffect, useState, useMemo } from "react";
import { api } from "../api";
import { Card, Spinner, Badge, Switch } from "../components/ui";
import { useLang } from "../i18n";
import { localizeTweak } from "../localize";
import { HwWarnings, RiskBadge, RiskNotice } from "../components/HwWarnings";
import { useHwProfile } from "../hooks/useHwProfile";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

type GpuTweak = {
  id: string;
  name: string;
  category: string;
  vendor: string;
  description: string;
  impact: string;
  risk: string;
  reboot: boolean;
  status: "applied" | "not_applied" | "partial" | "unknown";
  needsDriverKey: boolean;
  driverKeyMissing: boolean;
  canRevert: boolean;
  /** Legacy registry value current drivers ignore: undo only, never apply. */
  deprecated?: boolean;
};

type ReBar = {
  active: boolean | null;
  bar1Mb: number | null;
  vramMb: number | null;
  note: string;
};

type ScanData = {
  vendor: "nvidia" | "amd" | "intel" | "unknown";
  name: string;
  driverKey: string;
  tweaks: GpuTweak[];
  supported: boolean;
  rebar?: ReBar;
};

const VENDOR_COLOR: Record<string, string> = {
  nvidia: "#76b900",
  amd:    "#ed1c24",
  intel:  "#0071c5",
  unknown:"var(--muted)",
};

const STATUS_CLS: Record<string, string> = {
  applied:     "st-applied",
  not_applied: "st-unknown",
  partial:     "st-partial",
  unknown:     "st-unknown",
};

export default function GpuTweaks({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const [data, setData]   = useState<ScanData | null>(null);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy]   = useState<string | null>(null);
  const [lastLog, setLastLog] = useState<Record<string, string>>({});
  const [open, setOpen]   = useState<string | null>(null);
  const [err, setErr]     = useState("");
  useFeatureFocus(focusId, !!data);
  const [pendingApply, setPendingApply] = useState<string | null>(null);
  const profile = useHwProfile();

  const VENDOR_LABEL: Record<string, string> = {
    nvidia: "NVIDIA",
    amd:    "AMD",
    intel:  "Intel",
    unknown: t("unknown"),
  };

  const STATUS_LABEL: Record<string, string> = {
    applied:     t("gpuStatusApplied"),
    not_applied: t("gpuStatusNot"),
    partial:     t("gpuStatusPartial"),
    unknown:     t("unknown"),
  };

  const pushFor = (id: string, m: string) => {
    setLastLog((prev) => ({ ...prev, [id]: m }));
  };

  const refresh = () => {
    setPendingApply(null);
    setLoading(true);
    setErr("");
    api.gpuScan()
      .then(setData)
      .catch((e) => setErr(String(e)))
      .finally(() => setLoading(false));
  };

  useEffect(() => { refresh(); }, []);

  const doApply = async (tw: GpuTweak) => {
    if (!data) return;
    setBusy(tw.id);
    pushFor(tw.id, `${t("logApplying")} ${tw.name}…`);
    try {
      await api.gpuTweakApply(tw.id, data.driverKey);
      pushFor(tw.id, `✔ ${tw.name} ${t("gpuLogApplied")}${tw.reboot ? ` ${t("gpuRebootLog")}` : ""}`);
    } catch (e: any) {
      pushFor(tw.id, `✘ ${tw.name}: ${e}`);
    } finally {
      setBusy(null);
      setPendingApply(null);
      refresh();
    }
  };

  const doRevert = async (tw: GpuTweak) => {
    if (!data) return;
    setBusy(tw.id);
    pushFor(tw.id, `${t("logReverting")} ${tw.name}…`);
    try {
      await api.gpuTweakRevert(tw.id, data.driverKey);
      pushFor(tw.id, `↩ ${tw.name} ${t("gpuLogReset")}`);
    } catch (e: any) {
      pushFor(tw.id, `✘ ${tw.name}: ${e}`);
    } finally {
      setBusy(null);
      refresh();
    }
  };

  const applicableTweaks = useMemo(() => {
    if (!data) return [];
    return data.tweaks.filter((tw: any) => tw.applicable !== false);
  }, [data]);

  const cats = useMemo(() => {
    return [...new Set(applicableTweaks.map((tw: any) => tw.category))];
  }, [applicableTweaks]);

  const appliedCount = applicableTweaks.filter((tw: any) => tw.status === "applied").length;
  const totalCount   = applicableTweaks.length;

  return (
    <>
      <h1 className="page-title">{t("gpuTitle")}</h1>
      <div className="page-sub">{t("gpuSub")}</div>
      <HwWarnings page="gpu_tweaks" />

      {loading && <><Spinner /> <span className="muted">{t("gpuLoading")}</span></>}
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}

      {data && (
        <>
          {/* GPU info card */}
          <Card title={t("gpuDetected")}>
            <div style={{ display: "flex", alignItems: "center", gap: 20, flexWrap: "wrap" }}>
              <div
                style={{
                  background: `${VENDOR_COLOR[data.vendor]}22`,
                  border: `1px solid ${VENDOR_COLOR[data.vendor]}66`,
                  borderRadius: 10,
                  padding: "8px 18px",
                  fontWeight: 700,
                  fontSize: 18,
                  color: VENDOR_COLOR[data.vendor],
                  letterSpacing: 1,
                }}
              >
                {VENDOR_LABEL[data.vendor]}
              </div>
              <div>
                <div style={{ fontWeight: 600, fontSize: 15 }}>{data.name}</div>
                {data.driverKey && (
                  <div className="mono muted" style={{ fontSize: 11, marginTop: 2 }}>
                    HKLM\{data.driverKey}
                  </div>
                )}
              </div>
              <div style={{ marginLeft: "auto", textAlign: "right" }}>
                <div style={{ fontSize: 22, fontWeight: 800, color: "var(--accent)" }}>
                  {appliedCount}/{totalCount}
                </div>
                <div className="muted" style={{ fontSize: 11 }}>{t("gpuActiveCount")}</div>
              </div>
              <button className="btn ghost small" onClick={refresh} disabled={loading}>
                {loading ? <Spinner /> : `↻ ${t("gpuRescan")}`}
              </button>
            </div>

            {!data.supported && (
              <div style={{ color: "var(--yellow)", marginTop: 14, fontSize: 13 }}>
                {t("gpuNoSupport")}
              </div>
            )}

            {/* ReBAR / SAM status */}
            {data.rebar && (
              <div style={{
                marginTop: 14,
                padding: "10px 14px",
                borderRadius: 6,
                background: data.rebar.active === true
                  ? "rgba(80,200,120,0.08)"
                  : data.rebar.active === false
                  ? "rgba(255,160,40,0.08)"
                  : "var(--bg2)",
                border: `1px solid ${data.rebar.active === true ? "var(--green)" : data.rebar.active === false ? "var(--orange)" : "var(--border)"}`,
                display: "flex", gap: 12, alignItems: "center", flexWrap: "wrap",
              }}>
                <span style={{ fontSize: 18 }}>
                  {data.rebar.active === true ? "✅" : data.rebar.active === false ? "⚠️" : "❓"}
                </span>
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 700, fontSize: 13 }}>
                    Resizable BAR (ReBAR / SAM)
                    {data.rebar.active === true && <span style={{ color: "var(--green)", marginLeft: 8 }}>{t("gpuActive")}</span>}
                    {data.rebar.active === false && <span style={{ color: "var(--orange)", marginLeft: 8 }}>{t("gpuNotActive")}</span>}
                  </div>
                  <div className="muted" style={{ fontSize: 11, marginTop: 2 }}>
                    {data.rebar.note}
                    {data.rebar.active === false && (
                      <span> {t("gpuReBarHint")}</span>
                    )}
                  </div>
                </div>
                {data.rebar.bar1Mb && (
                  <div className="muted" style={{ fontSize: 11, textAlign: "right" }}>
                    {t("gpuBar1")} {data.rebar.bar1Mb} MB<br />{t("gpuVram")} {data.rebar.vramMb} MB
                  </div>
                )}
              </div>
            )}
          </Card>

          {/* Tweak categories */}
          {data.supported && cats.map((cat) => {
            const tweaks = applicableTweaks.filter((tw: any) => tw.category === cat);
            return (
              <div key={cat} className="mt">
                <h3
                  style={{
                    color: "var(--muted)",
                    textTransform: "uppercase",
                    fontSize: 11,
                    letterSpacing: ".5px",
                    marginBottom: 8,
                    fontWeight: 600,
                  }}
                >
                  {cat}
                </h3>
                {tweaks.map((tw) => {
                  tw = localizeTweak(tw, lang);
                  const isBusy   = busy === tw.id;
                  const isOpen   = open === tw.id;
                  // Treat "partial" as applied for the buttons: the tweak IS
                  // applied, some values just settle only after a reboot. Showing
                  // Apply again would look permanently stuck. Undo stays available.
                  // An open journal entry (canRevert) also counts: after a driver
                  // reinstall the values are reset but the earlier apply must be
                  // undone before the tweak can be applied again.
                  const applied  = tw.status === "applied" || tw.status === "partial" || tw.canRevert;
                  const blocked  = tw.driverKeyMissing;
                  // Every GPU tweak writes HKLM (driver class key), so all of them need admin.
                  const needsAdmin = !admin;
                  const hwRisk   = profile?.tweakRisks?.[tw.id];
                  const requiresConfirm = !applied && (tw.risk === "High" || hwRisk?.severity === "danger");

                  return (
                    <div className="tweak" key={tw.id} data-focus-id={tw.id} style={{ opacity: blocked ? 0.5 : 1 }}>
                      <div className="tweak-head">
                        <span
                          className="tweak-name"
                          style={{ color: applied ? VENDOR_COLOR[data.vendor] : undefined }}
                        >
                          {tw.name}
                        </span>
                        <Badge cls={`risk-${tw.risk}`}>{t(tw.risk === "Low" ? "riskLow" : tw.risk === "Medium" ? "riskMedium" : "riskHigh")}</Badge>
                        <RiskBadge id={tw.id} />
                        <Badge cls={STATUS_CLS[tw.status]}>{STATUS_LABEL[tw.status]}</Badge>
                        {tw.reboot && (
                          <Badge cls="st-partial">{t("gpuRebootBadge")}</Badge>
                        )}
                        {tw.deprecated && <Badge cls="st-unknown">{t("gpuDeprecated")}</Badge>}
                        <button
                          className="btn small ghost"
                          onClick={() => setOpen(isOpen ? null : tw.id)}
                        >
                          {isOpen ? "▲" : "▼"}
                        </button>
                        {/* On = applied; off = undo. A tweak with a hardware
                            danger warning opens the risk review first. */}
                        {(applied ? tw.canRevert : !tw.deprecated) ? (
                          <Switch
                            on={applied}
                            partial={tw.status === "partial"}
                            label={tw.name}
                            busy={isBusy}
                            disabled={blocked || needsAdmin}
                            title={blocked ? t("gpuNoKey") : needsAdmin ? t("bootAdminNeeded") : requiresConfirm ? t("gpuRiskReviewTitle") : ""}
                            onChange={(next) => {
                              if (!next) doRevert(tw);
                              else if (requiresConfirm) { setPendingApply(tw.id); setOpen(tw.id); }
                              else doApply(tw);
                            }}
                          />
                        ) : applied ? <span className="muted" style={{ fontSize: 11 }}>{t("gpuStatusApplied")}</span> : null}
                      </div>
                      {isOpen && (
                        <div className="tweak-desc" style={{ marginTop: 6 }}>
                          <div style={{ marginBottom: 4 }}>{tw.description}</div>
                          <div className="muted" style={{ fontSize: 12 }}>
                            {t("gpuImpact")} {tw.impact}
                          </div>
                          {tw.driverKeyMissing && (
                            <div style={{ color: "var(--orange)", fontSize: 12, marginTop: 4 }}>
                              {t("gpuNoKeyDesc")}
                            </div>
                          )}
                          {needsAdmin && (
                            <div style={{ color: "var(--orange)", fontSize: 12, marginTop: 4 }}>
                              {t("gpuNeedsAdmin")}
                            </div>
                          )}
                          <RiskNotice id={tw.id} />
                          {requiresConfirm && pendingApply === tw.id && tw.risk === "High" && (
                            <div role="alert" style={{ color: "var(--red)" }}>{t("gpuHighRiskWarning")}</div>
                          )}
                          {requiresConfirm && pendingApply === tw.id && (
                            <div className="row" style={{ marginTop: 8, gap: 8 }}>
                              <button
                                className="btn small"
                                style={{ background: "var(--red)", borderColor: "var(--red)" }}
                                disabled={isBusy || blocked || needsAdmin}
                                onClick={() => doApply(tw)}
                              >
                                {isBusy ? <Spinner /> : `⚠ ${t("applyAnyway")}`}
                              </button>
                              <button className="btn small ghost" onClick={() => setPendingApply(null)}>
                                {t("cancel")}
                              </button>
                            </div>
                          )}
                        </div>
                      )}
                      {lastLog[tw.id] && (
                        <div className="muted" style={{ fontSize: 11, marginTop: 4 }}>
                          {lastLog[tw.id]}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })}

          {!data.supported && (
            <div style={{ color: "var(--orange)", fontSize: 13, marginTop: 12, padding: "10px 14px", background: "rgba(255,160,0,0.08)", borderRadius: 6, border: "1px solid var(--orange)" }}>
              ⚠ {t("gpuNoGpu")}
            </div>
          )}
        </>
      )}
    </>
  );
}
