export type ActivityStatus = "pending" | "returned" | "reportedIssues" | "rejected" | "starting" | "running" | "exited" | "failed" | "unavailable";
export type ActivityEntry = {
  id: string; startedAt: number; command: string; status: ActivityStatus;
  source: "app" | "local" | "helper"; details?: string; durationMs?: number | null;
  pid?: number | null; exitCode?: number | null; error?: string | null;
};
export type ProcessSnapshot = { local: ActivityEntry[]; helper: ActivityEntry[] | null; helperError?: string | null };

const LIMIT = 200;
let entries: ActivityEntry[] = [];
let sequence = 0;
let clearedAt = -1;
const listeners = new Set<() => void>();
function publish(next: ActivityEntry[]) {
  entries = next.slice(-LIMIT);
  listeners.forEach(listener => {
    try { listener(); } catch (error) { console.error("Activity log subscriber failed", error); }
  });
}
export const activityLog = {
  getSnapshot: () => entries,
  subscribe: (listener: () => void) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  },
  clear: () => { clearedAt = Date.now(); publish([]); },
  clearProcesses: () => publish(entries.filter(entry => entry.source === "app")),
};

function argumentDetails(args: unknown): string | undefined {
  if (args == null) return undefined;
  try { return JSON.stringify(args, (key, value) => {
    if (/password|secret|token|nonce|csv|notes/i.test(key)) return "[omitted]";
    if (typeof value === "string" && value.length > 2000) return `${value.slice(0, 2000)} [truncated]`;
    if (Array.isArray(value) && value.length > 30) return [...value.slice(0, 30), "[truncated]"];
    return value;
  }, 2)?.slice(0, 8000); }
  catch { return "[unavailable: could not serialize log details]"; }
}

function reportedIssue(value: unknown): string | undefined {
  if (!value || typeof value !== "object") return undefined;
  const result = value as Record<string, unknown>;
  if (typeof result.error === "string" && result.error) return result.error.slice(0, 2000);
  if (Array.isArray(result.errors) && result.errors.length) return argumentDetails(result.errors);
  if (typeof result.failed === "number" && result.failed > 0) return `failed: ${result.failed}`;
  if (Array.isArray(result.results)) {
    const failures = result.results.filter(item => item && typeof item === "object"
      && (item.ok === false || item.error));
    if (failures.length) return argumentDetails(failures);
  }
  return undefined;
}

export async function logInvocation<T>(command: string, args: unknown, run: () => Promise<T>): Promise<T> {
  const id = `app-${++sequence}`;
  const startedAt = Date.now();
  const started = performance.now();
  publish([...entries, { id, startedAt, command, source: "app", status: "pending", details: argumentDetails(args) }]);
  const finish = (status: ActivityStatus, error?: string) => publish(entries.map(entry =>
    entry.id === id ? { ...entry, status, error, durationMs: Math.round(performance.now() - started) } : entry));
  try {
    const value = await run();
    const issue = reportedIssue(value);
    finish(issue ? "reportedIssues" : "returned", issue);
    return value;
  } catch (error) {
    finish("rejected", String(error).slice(0, 2000));
    throw error;
  }
}

export function mergeProcesses(snapshot: ProcessSnapshot) {
  const merged = new Map(entries.map(entry => [entry.id, entry]));
  for (const source of ["local", "helper"] as const) {
    const records = snapshot[source];
    // null means the helper is busy; [] is a complete empty snapshot.
    if (records === null) continue;
    const retained = new Set(records.map(entry => entry.id));
    for (const entry of merged.values()) {
      if (entry.source === source && ["starting", "running"].includes(entry.status) && !retained.has(entry.id)) {
        merged.set(entry.id, { ...entry, status: "unavailable" });
      }
    }
    for (const entry of records) {
      if (entry.startedAt > clearedAt) merged.set(entry.id, { ...entry, source });
    }
  }
  publish([...merged.values()].sort((a, b) => a.startedAt - b.startedAt));
}
