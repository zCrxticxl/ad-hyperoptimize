import { useEffect, useSyncExternalStore } from "react";
import { api } from "../api";
import { useLang } from "../i18n";
import { localizeWarning, localizeRisk } from "../localize";

export type HwWarning = {
  page: string;
  id: string;
  severity: "info" | "warning" | "danger";
  title: string;
  message: string;
};

export type HwProfile = {
  diagnostics?: HwDiagnostic[];
  error?: string;
  cpu: {
    name: string;
    cores: number;
    threads: number;
    maxMhz: number;
    tier: "budget" | "mid" | "high" | "unknown";
  };
  gpu: {
    name: string;
    vramMb: number;
    driver: string;
    tier: "integrated" | "budget" | "mid" | "high" | "unknown";
    isIntegrated: boolean;
    isOlderArch: boolean;
  };
  ram: {
    totalMb: number;
    speedMhz: number;
    ramType?: "DDR4" | "DDR5";
    sticks: number;
    tier: "low" | "ok" | "good" | "unknown";
  };
  storage: {
    hasNvme: boolean;
    hasSsd: boolean;
    hasHdd: boolean;
    complete?: boolean;
    tier: "nvme" | "sata_ssd" | "hdd" | "unknown";
  };
  isLaptop: boolean | null;
  isWifi: boolean | null;
  warnings: HwWarning[];
  tweakRisks: Record<string, TweakRisk>;
};

export type HwDiagnostic = {
  component: "cpu" | "gpu" | "ram" | "storage" | "platform" | "network" | "profile";
  reason: "accessDenied" | "providerUnavailable" | "queryFailed" | "notReported" | "incomplete";
  source?: string;
  detail?: string;
};

export type TweakRisk = {
  severity: "info" | "warning" | "danger";
  title: string;
  message: string;
};

// One shared request and snapshot for every mounted consumer, including those
// that subscribed after the cache was populated.
type ProfileState = { profile: HwProfile | null; loading: boolean; error: string | null; updatedAt: number | null };
let state: ProfileState = { profile: null, loading: false, error: null, updatedAt: null };
let pending: Promise<void> | null = null;
const listeners = new Set<() => void>();
const snapshot = () => state;
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};
function publish(next: ProfileState) {
  state = next;
  listeners.forEach(listener => listener());
}

export function refreshHwProfile(): Promise<void> {
  if (pending) return pending;
  // Defer invocation so pending is assigned before subscribers can request again.
  pending = Promise.resolve().then(() => api.hwProfile())
    .then((profile: HwProfile) => {
      if (profile.error) throw new Error(profile.error);
      publish({ profile, loading: true, error: null, updatedAt: Date.now() });
    })
    .catch((error: unknown) => {
      publish({ ...state, error: String(error) });
    })
    .finally(() => {
      pending = null;
      publish({ ...state, loading: false });
    });
  publish({ ...state, loading: true, error: null });
  return pending;
}

export function useHwProfileState() {
  const current = useSyncExternalStore(subscribe, snapshot);
  useEffect(() => {
    if (!state.profile && !state.error) void refreshHwProfile();
  }, []);
  return { ...current, refresh: refreshHwProfile };
}

export function useHwProfile(): HwProfile | null {
  return useHwProfileState().profile;
}

export function useHwWarnings(page: string): HwWarning[] {
  const profile = useHwProfile();
  const { lang } = useLang();
  if (!profile) return [];
  return profile.warnings.filter(w => w.page === page).map(w => localizeWarning(w, lang));
}

// Hardware-aware risk verdict for one specific tweak id, or undefined if this
// tweak has no known hardware-specific risk on the detected system.
export function useTweakRisk(id: string): TweakRisk | undefined {
  const profile = useHwProfile();
  const { lang } = useLang();
  const risk = profile?.tweakRisks?.[id];
  return risk ? localizeRisk(risk, id, lang) : undefined;
}
