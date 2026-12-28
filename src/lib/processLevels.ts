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
  service: boolean; restart: boolean; procs: number; memMb: number; reason: "used" | "unknown" | null;
};
export type Starter = {
  key: string; kind: "startup" | "task" | "service"; label: string; enabled: boolean;
  group: string; advice: "suggest" | "choice" | "never";
};
export type Counts = { processes: number; usedMb: number; time: number };
export type LevelScan = {
  now: Counts; entries: LevelEntry[]; starters: Starter[];
  active: { level: number | null; keys: string[]; before: Counts | null; restartPending?: boolean };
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
      cpu: Math.round(list.reduce((s, p) => s + p.cpu, 0) * 10) / 10,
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
    ...entries.filter((e) => pick(e.id, !e.reason)).map((e) => e.id),
    ...starters.filter((s) => pick(s.key, s.advice === "suggest")).map((s) => s.key),
  ]);
}

/** Processes and memory left after a selection. An estimate: services that are
 * turned off anyway do not count again when the rest is combined. */
export function estimate(scan: LevelScan, selected: Set<string>, closing: Group[]) {
  const chosen = scan.entries.filter((e) => e.state === "on" && selected.has(e.id));
  const services = chosen.filter((e) => e.service).reduce((s, e) => s + e.procs, 0);
  const less = chosen.reduce(
    (s, e) => s + (e.id === COMBINE ? Math.max(0, e.procs - services) : e.procs), 0)
    + closing.reduce((s, g) => s + g.closable.length, 0);
  const memory = chosen.reduce((s, e) => s + e.memMb, 0)
    + closing.reduce((s, g) => s + g.closable.reduce((m, p) => m + p.memMb, 0), 0);
  return {
    processes: Math.max(0, scan.now.processes - less),
    usedMb: Math.max(0, scan.now.usedMb - memory),
  };
}

/** Entries changed here that the new selection turns back on. */
export const resetKeys = (scan: LevelScan, selected: Set<string>) =>
  scan.active.keys.filter((k) => !selected.has(k));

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
