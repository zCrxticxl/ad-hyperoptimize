import React from "react";
import { useLang } from "../i18n";
import { ThrottleCard } from "../components/diag/ThrottleCard";
import { PregameCard } from "../components/diag/PregameCard";
import { StutterCard } from "../components/diag/StutterCard";
import { DisplayCard } from "../components/diag/DisplayCard";
import { InputCard } from "../components/diag/InputCard";
import { AudioCard } from "../components/diag/AudioCard";
import { StorageCard } from "../components/diag/StorageCard";
import { NetworkCard } from "../components/diag/NetworkCard";
import { OverlayCard } from "../components/diag/OverlayCard";
import { IntegrationCards } from "../components/diag/IntegrationCards";

/** Gaming diagnostics: measurements that find real causes of low FPS and
 * stutter, with explicit controls for reversible game settings. */
export default function GameDiag({ admin }: { admin: boolean }) {
  const { t } = useLang();
  return (
    <>
      <h1 className="page-title">{t("navGameDiag")}</h1>
      <div className="page-sub">{t("toolDescGameDiag")}</div>
      <PregameCard admin={admin} />
      <div className="mt"><OverlayCard /></div>
      <IntegrationCards />
      <div className="mt"><ThrottleCard /></div>
      <div className="mt"><StutterCard /></div>
      <div className="mt"><DisplayCard /></div>
      <div className="mt"><NetworkCard /></div>
      <div className="mt"><InputCard /></div>
      <div className="mt"><AudioCard /></div>
      <div className="mt"><StorageCard /></div>
    </>
  );
}
