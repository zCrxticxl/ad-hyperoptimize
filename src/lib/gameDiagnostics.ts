export type GameWindow = { pid: number; started: string; name: string };
export type PlaybackDevice = {
  id: string; enabled: boolean; name: string; interface: string;
  sampleRate: number | null; bits: number | null; channels: number | null; hints: string[];
};
export type OverlaySample = {
  overlays: Record<string, string>; moduleError: string | null;
  listed: boolean | null; listError: string | null; foreground: boolean; gameMode: boolean | null;
};
export type VulkanLayer = { scope: string; view: string; manifest: string; enabled: boolean | null };
export type LayerOption = { id: string; undoable: boolean; status: string };
export type RgbConfig = { installed: boolean; profiles: string[]; entryId: string | null; command: string | null };
export type LibraryGame = { name: string; path: string; launcher: string; steamAppId?: number | null };
export type ModLog = { name: string; warnings: number; errors: number; modified: string | null };
export type CrashEvent = { kind: string; time: string; provider: string; id: number; app: string | null; module: string | null; code: string | null; detail: string };
export type CrashReport = {
  events: CrashEvent[]; errors: string[]; dumps?: { name: string; code: string | null; drivers: string[]; error: string | null }[]; dumpError?: string;
};

export function groupCrashes(events: CrashEvent[]) {
  const grouped = new Map<string, { event: CrashEvent; count: number }>();
  for (const event of events) {
    const key = JSON.stringify([event.provider, event.id, event.app, event.module, event.code,
      event.app || event.module || event.code ? null : event.detail]);
    const group = grouped.get(key);
    if (!group) grouped.set(key, { event, count: 1 });
    else {
      group.count++;
      if (Date.parse(event.time) > Date.parse(group.event.time)) group.event = event;
    }
  }
  return [...grouped.values()].sort((a, b) => Date.parse(b.event.time) - Date.parse(a.event.time));
}
