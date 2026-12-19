import React, { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../api";
import { useLang, type TKey } from "../../i18n";
import type { PlaybackDevice } from "../../lib/gameDiagnostics";
import { ErrorBanner, Spinner, Switch } from "../ui";
import { GameDiagnosticPanel } from "./GameDiagnosticPanel";

export function AudioCard() {
  const { t } = useLang();
  const [devices, setDevices] = useState<PlaybackDevice[]>([]);
  const [reading, setReading] = useState(true);
  const [changing, setChanging] = useState("");
  const [readError, setReadError] = useState("");
  const [writeError, setWriteError] = useState("");
  const request = useRef(0);
  const load = useCallback(async () => {
    const sequence = ++request.current;
    setReading(true);
    try {
      const result = await api.audioCheck();
      if (sequence !== request.current) return;
      setDevices(result.devices);
      setReadError(result.error ?? "");
    } catch (e) {
      if (sequence === request.current) { setReadError(String(e)); setDevices([]); }
    } finally {
      if (sequence === request.current) setReading(false);
    }
  }, []);
  useEffect(() => {
    void load();
    return () => { request.current++; };
  }, [load]);

  async function toggle(device: PlaybackDevice, enabled: boolean) {
    const label = [device.name, device.interface].filter(Boolean).join(" · ");
    if (!enabled && !window.confirm(t("audDisableConfirm").replace("{name}", label))) return;
    setChanging(device.id);
    setWriteError("");
    try {
      await api.audioSetEnabled(device.id, enabled);
    } catch (e) {
      setWriteError(String(e));
    } finally {
      await load();
      setChanging("");
    }
  }

  return <GameDiagnosticPanel icon="audio" title={t("audTitle")} description={t("audDesc")}
    action={<button className="btn small ghost" disabled={reading || !!changing}
      onClick={() => { setWriteError(""); void load(); }}>{t("audRefresh")}</button>}>
    <div className="gd-section">
      <ErrorBanner msg={readError} />
      <ErrorBanner msg={writeError} />
      {reading && !devices.length && <Spinner />}
      {!reading && !readError && !devices.length && <p className="gd-note">{t("audNone")}</p>}
      <ul className="gd-list">{devices.map((d, index) => {
        const format = [
          d.sampleRate && `${d.sampleRate / 1000} kHz`, d.bits && `${d.bits} Bit`,
          d.channels && `${d.channels} ${t("audChannels")}`,
        ].filter(Boolean).join(" · ");
        return <li className="gd-line" key={d.id || index}>
          <div className="gd-copy">
            <strong>{d.name}</strong>
            <span className="gd-meta">{[d.interface, format].filter(Boolean).join(" · ")}</span>
            {d.hints.map(h => <span className="gd-note" key={h}>{t(`audHint_${h}` as TKey)}</span>)}
          </div>
          {d.id && typeof d.enabled === "boolean" && <div className="row">
            <span className="gd-meta">{t(d.enabled ? "audActive" : "audInactive")}</span>
            <Switch label={[d.name, d.interface].filter(Boolean).join(" · ")} on={d.enabled}
              disabled={reading || !!changing} busy={changing === d.id} onChange={next => void toggle(d, next)} />
          </div>}
        </li>;
      })}</ul>
      {devices.length > 0 && <p className="gd-note">{t("audWhere")}</p>}
    </div>
  </GameDiagnosticPanel>;
}
