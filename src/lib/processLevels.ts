/** Pure logic of the process page: grouping, preselection and estimates. */

export type Proc = {
  pid: number; ppid?: number | null; name: string; cpu: number; memMb: number; path?: string;
  protected?: boolean; started: string | null; category?: Category; group?: string;
  close?: "suggest" | "choice" | "never"; own?: boolean;
};
export type Category = "program" | "service" | "driver" | "windows";
export type Group = {
  key: string; label: string; category: Category; cpu: number; memMb: number;
  /** Processes that may be ended. */
  closable: Proc[]; suggested: boolean; procs: Proc[];
};
export type LevelEntry = {
  id: string; level: number; state: "on" | "off" | "absent" | "error"; error?: string | null;
  service: boolean; restart: boolean; procs: number; memMb: number; running?: boolean; reason: "used" | "unknown" | "blocked" | null;
};
export type Starter = {
  key: string; kind: "startup" | "task" | "service"; label: string; enabled: boolean;
  group: string; advice: "suggest" | "choice" | "never";
};
export type Counts = { processes: number; usedMb: number; time: number };
export type Measurement = {
  processes: number; usedMb: number; svchost: number; cpu: number; uptime: number; programs: string[];
};
export function differences(before: Measurement, after: Measurement) {
  const only = (a: Measurement, b: Measurement) => a.programs.filter(p => !b.programs.includes(p));
  return {
    onlyBefore: only(before, after), onlyAfter: only(after, before),
    differentUptime: Math.abs(before.uptime - after.uptime) >= 3600
      && Math.max(before.uptime, after.uptime) >= 2 * Math.min(before.uptime, after.uptime),
  };
}
export type LevelScan = {
  revision: string | null; canUndo?: boolean;
  now: Counts; entries: LevelEntry[]; starters: Starter[];
  active: { level: number | null; partialLevel?: number | null; keys: string[]; restartPending?: boolean; pendingKeys?: string[];
    savings?: Record<string, Pick<LevelEntry, "procs" | "memMb" | "service">>;
    baseline?: Measurement | null; result?: Measurement | null; uptime?: number };
  error?: string | null;
};
export type LevelResult = { key: string; status: "changed" | "already" | "restored" | "failed"; error?: string; partial?: boolean };
export type CloseResult = { pid: number; name?: string; status: "closed" | "running" | "refused" | "failed"; error?: string };

export const CUSTOM = 5;
export const COMBINE = "combine_services";

export function groupProcesses(procs: Proc[]): Group[] {
  const groups = new Map<string, Proc[]>();
  for (const p of procs) {
    const key = `${p.category ?? "program"}|${p.group || p.name}`;
    groups.set(key, [...(groups.get(key) ?? []), p]);
  }
  return [...groups].map(([key, list]) => {
    const pids = new Set(list.map((p) => p.pid));
    // The program itself: started from outside the group, largest first.
    const roots = list.filter((p) => !p.ppid || !pids.has(p.ppid));
    const main = [...(roots.length ? roots : list)].sort((a, b) => b.memMb - a.memMb)[0];
    return {
      key,
      label: main.name,
      category: main.category ?? "program",
      cpu: Math.round(list.reduce((s, p) => s + (p.own ? 0 : p.cpu), 0) * 10) / 10,
      memMb: list.reduce((s, p) => s + p.memMb, 0),
      closable: list.filter((p) => p.started && !p.protected && p.close !== "never"),
      suggested: list.some((p) => p.close === "suggest"),
      procs: [...list].sort((a, b) => b.memMb - a.memMb),
    };
  });
}

/** Group key as the backend reports it for starters. */
export const groupId = (g: Group) => g.key.slice(g.key.indexOf("|") + 1);

/** Everything a level can change on this PC. Entries changed here earlier stay
 * in the list so they can be kept or turned back on. */
export function choices(scan: LevelScan, level: number) {
  const active = new Set(scan.active.keys);
  const entries = scan.entries.filter(
    (e) => (level === CUSTOM || e.level <= level) && (e.state === "on" || active.has(e.id)));
  const alreadyOff = scan.entries.filter(
    (e) => (level === CUSTOM || e.level <= level) && e.state === "off" && !active.has(e.id));
  const starters = level < 2 ? [] : scan.starters.filter((s) => s.advice !== "never"
    && (active.has(s.key) || (s.enabled && (level === CUSTOM || s.kind === "startup"))));
  return { entries, starters, alreadyOff };
}

export function preselected(scan: LevelScan, level: number, saved: string[] = []): Set<string> {
  const active = new Set(scan.active.keys);
  const { entries, starters } = choices(scan, level);
  const pick = level === CUSTOM
    ? (key: string) => active.has(key) || saved.includes(key)
    : (key: string, wanted: boolean) => active.has(key) || wanted;
  return new Set([
    ...entries.filter((e) => e.reason !== "blocked" && pick(e.id, !e.reason)).map((e) => e.id),
    ...starters.filter((s) => pick(s.key, s.advice === "suggest")).map((s) => s.key),
  ]);
}

/** Processes and memory left after a selection. An estimate: services that are
 * turned off anyway do not count again when the rest is combined. */
export function estimate(scan: LevelScan, selected: Set<string>, closing: Group[]) {
  const saved = scan.active.savings ?? {};
  const resets = resetKeys(scan, selected);
  if (resets.some(k => !saved[k])) return { processes: null, usedMb: null };
  const chosen = scan.entries.filter(e => e.state === "on" && selected.has(e.id));
  // A disabled service that is still running is already in the current count.
  const pending = new Set(scan.active.pendingKeys?.filter(k => k === COMBINE
    || scan.entries.some(e => e.id === k && e.service && e.running && e.state === "off")));
  const restored = resets.filter(k => !pending.has(k)).map(k => saved[k]);
  const waiting = [...pending].filter(k => selected.has(k) && saved[k]?.service).map(k => saved[k]);
  const sum = (items: { procs: number }[]) => items.reduce((n, e) => n + e.procs, 0);
  const memory = (items: { memMb: number }[]) => items.reduce((n, e) => n + e.memMb, 0);
  // A retained service still overlaps a combined host when only the combining rule is reset.
  const combined = scan.active.keys.includes(COMBINE) && !pending.has(COMBINE);
  const kept = scan.active.keys.filter(k => selected.has(k) && !pending.has(k) && saved[k]?.service).map(k => saved[k]);
  const previous = combined ? saved[COMBINE]?.procs ?? 0 : 0;
  const next = chosen.find(e => e.id === COMBINE)?.procs ?? (selected.has(COMBINE) ? saved[COMBINE]?.procs ?? 0 : 0);
  const retained = combined ? sum(kept) : 0;
  const hostDelta = Math.max(previous, retained + sum(restored.filter(e => e.service)))
    - Math.max(next, retained + sum(waiting) + sum(chosen.filter(e => e.service)));
  const extra = sum(resets.filter(k => k !== COMBINE && !saved[k].service).map(k => saved[k]))
    - sum(chosen.filter(e => !e.service && e.id !== COMBINE));
  const closed = closing.flatMap(g => g.closable);
  return {
    processes: Math.max(0, scan.now.processes + hostDelta + extra - closed.length),
    usedMb: Math.max(0, scan.now.usedMb + memory(restored) - memory(waiting) - memory(chosen) - memory(closed)),
  };
}

/** Entries changed here that the new selection turns back on. */
export const resetKeys = (scan: LevelScan, selected: Set<string>) =>
  scan.active.keys.filter((k) => !selected.has(k)
    && (!k.includes("|") || scan.starters.some((s) => s.key === k)));

const SAVED = "processLevels.custom";
export function savedSelection(): string[] {
  try {
    const value = JSON.parse(localStorage.getItem(SAVED) ?? "[]");
    return Array.isArray(value) ? value.filter((v) => typeof v === "string") : [];
  } catch {
    return [];
  }
}
export function saveSelection(keys: string[]) {
  // Private mode or a full store: the selection still applies, it is only not remembered.
  try { localStorage.setItem(SAVED, JSON.stringify(keys)); } catch { /* not remembered */ }
}
