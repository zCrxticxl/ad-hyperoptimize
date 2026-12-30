import React, { useEffect, useState, useMemo } from "react";
import { api } from "../api";
import { Card, ErrorBanner, ScrollTable, Spinner, Switch } from "../components/ui";
import { useLang } from "../i18n";
import { engineText } from "../lib/engineText";
import { useFeatureFocus } from "../hooks/useFeatureFocus";

type Task = {
  path: string;
  name: string;
  state: string;
  enabled: boolean;
  isBloat: boolean;
  reason: string;
  origin: "windows" | "thirdparty";
  author?: string;
  created?: string | null;
  lastRun?: string | null;
  exec?: string;
};

type Tab = "bloat" | "third" | "all";
type SortKey = "name" | "path" | "created" | "lastrun";

function pathCategory(path: string): string {
  const parts = path.replace(/\\/g, "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || path;
}

const fmtDate = (iso: string) =>
  new Date(iso).toLocaleDateString(undefined, { year: "numeric", month: "2-digit", day: "2-digit" });

const fmtDateTime = (iso: string) =>
  new Date(iso).toLocaleString(undefined, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });

export default function ScheduledTasks({ admin, focusId }: { admin: boolean; focusId?: string }) {
  const { t, lang } = useLang();
  const [data, setData] = useState<{ tasks: Task[]; bloatCount: number } | null>(null);
  const [err, setErr] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("bloat");
  const [search, setSearch] = useState("");
  const [sort, setSort] = useState<{ key: SortKey; dir: 1 | -1 }>({ key: "path", dir: 1 });
  useEffect(() => {
    if (focusId) { setTab("all"); setSearch(""); }
  }, [focusId]);
  useFeatureFocus(focusId, !!data && (!focusId || (tab === "all" && !search)));

  const load = () => {
    setErr("");
    return api
      .schedTasksList()
      .then((r) => {
        if (r?.error || !Array.isArray(r?.tasks)) throw new Error(r?.error || t("repIncomplete"));
        setErr("");
        setData(r);
      })
      .catch((e) => {
        setData(null);
        setErr(String(e));
      });
  };

  useEffect(() => { load(); }, []);

  const tasks = useMemo(() => {
    if (!data) return [];
    let list = data.tasks;
    if (tab === "bloat") list = list.filter((task) => task.isBloat);
    if (tab === "third") list = list.filter((task) => task.origin === "thirdparty");
    if (search.trim()) {
      const q = search.toLowerCase();
      list = list.filter(
        (task) =>
          task.name.toLowerCase().includes(q) ||
          task.path.toLowerCase().includes(q) ||
          (task.exec ?? "").toLowerCase().includes(q) ||
          (task.author ?? "").toLowerCase().includes(q)
      );
    }
    const sortVal = (task: Task): string | null => {
      switch (sort.key) {
        case "name": return task.name.toLowerCase();
        case "path": return task.path.toLowerCase();
        case "created": return task.created ?? null;
        case "lastrun": return task.lastRun ?? null;
      }
    };
    return [...list].sort((a, b) => {
      const va = sortVal(a);
      const vb = sortVal(b);
      if (va === null && vb === null) return a.path.localeCompare(b.path) || a.name.localeCompare(b.name);
      if (va === null) return 1;
      if (vb === null) return -1;
      return va.localeCompare(vb) * sort.dir;
    });
  }, [data, tab, search, sort]);

  const toggleSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, dir: s.dir === 1 ? -1 : 1 } : { key, dir: 1 }));

  const th = (key: SortKey, label: string) => {
    const active = sort.key === key;
    return (
      <th
        scope="col"
        onClick={() => toggleSort(key)}
        aria-sort={active ? (sort.dir === 1 ? "ascending" : "descending") : "none"}
        style={{ cursor: "pointer", userSelect: "none", whiteSpace: "nowrap" }}
      >
        {label}
        {active && <span aria-hidden="true">{sort.dir === 1 ? " ▲" : " ▼"}</span>}
      </th>
    );
  };

  const toggle = async (task: Task) => {
    const key = task.path + task.name;
    setBusy(key);
    setErr("");
    try {
      await api.schedTaskToggle(task.path, task.name, !task.enabled);
      await load();
    } catch (e: any) {
      setErr(engineText(String(e), lang));
    } finally {
      setBusy(null);
    }
  };

  const activeBloat = data?.tasks.filter((task) => task.isBloat && task.enabled) ?? [];
  const disableBloat = async () => {
    const names = activeBloat.map((task) => `- ${task.name}`).join("\n");
    if (!window.confirm(`${t("schedBulkConfirm").replace("{n}", String(activeBloat.length))}\n\n${names}`)) return;
    setErr("");
    const errors: string[] = [];
    for (const task of activeBloat) {
      setBusy(task.path + task.name);
      try {
        await api.schedTaskToggle(task.path, task.name, false);
      } catch (e) {
        errors.push(`${task.name}: ${engineText(String(e), lang)}`);
      }
    }
    await load();
    if (errors.length) setErr(prev => [...errors, prev].filter(Boolean).join("\n"));
    setBusy(null);
  };

  const totalCount = data?.tasks.length ?? 0;
  const bloatCount = data?.bloatCount ?? 0;
  const thirdCount = data?.tasks.filter((task) => task.origin === "thirdparty").length ?? 0;
  const activeCount = tasks.filter((task) => task.enabled).length;

  return (
    <>
      <h1 className="page-title">{t("schedTitle")}</h1>
      <div className="page-sub">{t("schedSub")}</div>

      {!data && err && <ErrorBanner msg={err} onRetry={load} />}
      {!data && !err && <><Spinner /> <span className="muted">{t("schedLoading")}</span></>}
      {data && err && <div style={{ color: "var(--red)", marginBottom: 10, whiteSpace: "pre-line" }}>{err}</div>}

      {data && (
        <>
          {/* Summary chips */}
          <div style={{ display: "flex", gap: 12, marginBottom: 16, flexWrap: "wrap" }}>
            <div className="stat-chip">
              <span className="chip-val">{totalCount}</span>
              <span className="chip-lbl">{t("schedTotal")}</span>
            </div>
            <div className="stat-chip" style={{ borderColor: "var(--yellow)" }}>
              <span className="chip-val" style={{ color: "var(--yellow)" }}>{bloatCount}</span>
              <span className="chip-lbl">{t("schedBloat")}</span>
            </div>
            <div className="stat-chip" style={{ borderColor: "var(--accent)" }}>
              <span className="chip-val" style={{ color: "var(--accent)" }}>{thirdCount}</span>
              <span className="chip-lbl">{t("schedThird")}</span>
            </div>
            <div className="stat-chip" style={{ borderColor: "var(--green)" }}>
              <span className="chip-val" style={{ color: "var(--green)" }}>{activeCount}</span>
              <span className="chip-lbl">{t("schedActive")}</span>
            </div>
          </div>

          {/* Tabs + Search */}
          <div style={{ display: "flex", gap: 8, marginBottom: 14, alignItems: "center", flexWrap: "wrap" }}>
            <button
              className={`btn small ${tab === "bloat" ? "" : "ghost"}`}
              onClick={() => setTab("bloat")}
            >
              {t("schedBloatTab")} ({bloatCount})
            </button>
            <button
              className={`btn small ${tab === "third" ? "" : "ghost"}`}
              onClick={() => setTab("third")}
            >
              {t("schedThird")} ({thirdCount})
            </button>
            <button
              className={`btn small ${tab === "all" ? "" : "ghost"}`}
              onClick={() => setTab("all")}
            >
              {t("schedAllTab")} ({totalCount})
            </button>
            {tab === "bloat" && (
              <button
                className="btn small"
                disabled={!!busy || !admin || !activeBloat.length}
                title={!admin ? t("schedAdminTitle") : ""}
                onClick={disableBloat}
              >
                {t("svcDisableAll")}
              </button>
            )}
            <input
              type="text"
              aria-label={t("search")} placeholder={t("search")}
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              style={{
                marginLeft: "auto",
                background: "var(--bg2)",
                border: "1px solid var(--border)",
                borderRadius: 6,
                padding: "4px 10px",
                color: "var(--fg)",
                fontSize: 13,
                width: 220,
              }}
            />
          </div>

          <Card title={`${tasks.length} ${t("schedShown")} · ${activeCount} ${t("active")}`}>
            <ScrollTable>
              <thead>
                <tr>
                  {th("name", t("schedTaskCol"))}
                  {th("path", t("schedCategory"))}
                  {tab === "bloat" && <th scope="col">{t("schedDescription")}</th>}
                  {th("created", t("schedCreated"))}
                  {th("lastrun", t("schedLastRun"))}
                  <th scope="col">{t("status")}</th>
                </tr>
              </thead>
              <tbody>
                {tasks.map((task) => {
                  const key = task.path + task.name;
                  const isBusy = busy === key;
                  const isThird = task.origin === "thirdparty";
                  const badgeTip = [task.author, task.exec].filter(Boolean).join("\n");
                  return (
                    <tr key={key} data-focus-id={JSON.stringify([task.path, task.name])} style={{ color: task.enabled ? undefined : "var(--muted)" }}>
                      <td style={{ fontWeight: 600, minWidth: 220 }}>
                        {task.name}
                        {tab !== "third" && isThird && (
                          <span
                            title={badgeTip}
                            style={{
                              marginLeft: 6,
                              fontSize: 10,
                              background: "var(--accent)",
                              color: "#fff",
                              borderRadius: 4,
                              padding: "1px 5px",
                            }}
                          >
                            {t("schedThird")}
                          </span>
                        )}
                        {task.isBloat && tab !== "bloat" && (
                          <span
                            title={engineText(task.reason, lang)}
                            style={{
                              marginLeft: 6,
                              fontSize: 10,
                              background: "var(--yellow)",
                              color: "#000",
                              borderRadius: 4,
                              padding: "1px 5px",
                            }}
                          >
                            bloat
                          </span>
                        )}
                        {tab === "third" && task.exec && (
                          <div
                            className="muted"
                            title={badgeTip}
                            style={{
                              fontWeight: 400,
                              fontSize: 11,
                              maxWidth: 300,
                              overflow: "hidden",
                              textOverflow: "ellipsis",
                              whiteSpace: "nowrap",
                            }}
                          >
                            {task.exec}
                          </div>
                        )}
                      </td>
                      <td className="muted" style={{ whiteSpace: "nowrap", fontSize: 12 }}>
                        {pathCategory(task.path)}
                      </td>
                      {tab === "bloat" && (
                        <td
                          className="muted"
                          style={{ fontSize: 12, maxWidth: 380, lineHeight: 1.4 }}
                        >
                          {engineText(task.reason, lang)}
                        </td>
                      )}
                      <td className="muted" style={{ whiteSpace: "nowrap", fontSize: 12 }} title={task.created ?? ""}>
                        {task.created ? fmtDate(task.created) : "—"}
                      </td>
                      <td className="muted" style={{ whiteSpace: "nowrap", fontSize: 12 }} title={task.lastRun ?? ""}>
                        {task.lastRun ? fmtDateTime(task.lastRun) : "—"}
                      </td>
                      <td style={{ width: 70 }}>
                        <Switch
                          on={task.enabled}
                          label={task.name}
                          busy={isBusy}
                          disabled={!!busy || !admin}
                          title={!admin ? t("schedAdminTitle") : ""}
                          onChange={() => toggle(task)}
                        />
                      </td>
                    </tr>
                  );
                })}
                {tasks.length === 0 && (
                  <tr>
                    <td colSpan={tab === "bloat" ? 6 : 5} className="muted">
                      {t("schedEmpty")}
                    </td>
                  </tr>
                )}
              </tbody>
            </ScrollTable>
            {!admin && (
              <div className="muted mt" style={{ fontSize: 12, color: "var(--yellow)" }}>
                {t("schedAdminWarn")}
              </div>
            )}
            <div className="muted mt" style={{ fontSize: 12 }}>
              {t("schedTip")}
            </div>
          </Card>
        </>
      )}
    </>
  );
}
