import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, fmtBytes } from "../api";
import { useSelectionConfirmation } from "../hooks/useSelectionConfirmation";
import { Card, Spinner } from "../components/ui";
import { useLang } from "../i18n";
import { Organizer } from "../components/Organizer";

// ── types ────────────────────────────────────────────────────────────────────

type Drive = {
  name: string; root: string;
  used: number; free: number; total: number; pct: number;
  usedFmt: string; freeFmt: string; totFmt: string;
};
type FileEntry   = { deleteTarget: string | null; path: string; name: string; size: number; sizeFmt: string; ext: string; modified: number };
type FolderEntry = { deleteTarget: string | null; path: string; name: string; relPath: string; size: number; sizeFmt: string; pct: number };
type LargestData = { files: FileEntry[]; folders: FolderEntry[]; fileCount: number; totalSize: number; totalSizeFmt: string; capped: boolean; skippedErrors?: number; excludedEntries?: number };
type DupFile     = { path: string; name: string; modified: number };
type DupGroup    = { hash: string; size: number; sizeFmt: string; count: number; wasted: number; wastedFmt: string; files: DupFile[] };
type DupData     = { groups: DupGroup[]; totalWasted: number; totalWastedFmt: string; checked: number; capped?: boolean; skippedErrors?: number; excludedEntries?: number };
type TempBucket  = { label: string; count: number; size: number; sizeFmt: string; pct: number };
type TempData    = { buckets: TempBucket[]; totalCount: number; totalSize: number; totalSizeFmt: string; dirs: string[]; errors?: string[] };
type Tab         = "largest" | "duplicates" | "temp" | "organizer";

// ── helpers ───────────────────────────────────────────────────────────────────

const ts = (s: number) => (s ? new Date(s * 1000).toLocaleDateString() : "-");

function BarMini({ pct, color = "var(--accent)" }: { pct: number; color?: string }) {
  return (
    <div style={{ height: 4, background: "var(--border)", borderRadius: 2, width: "100%", marginTop: 4 }}>
      <div style={{ height: 4, borderRadius: 2, width: `${Math.min(pct, 100)}%`, background: color }} />
    </div>
  );
}

// ── Action bar ────────────────────────────────────────────────────────────────

type ActionBarProps = {
  selection: Set<string>;
  deleteTargets?: string[];
  recursive?: boolean;
  duplicateGroups?: DupGroup[];
  selectionSize: number; // total bytes of selected items
  deleteBlockedReason?: string;
  drives: Drive[];
  currentRoot: string;
  onClear: () => void;
  onDeleted: () => void;
  onMoved: () => void;
  mutationControl: MutationControl;
};
type MutationControl = { busy: boolean; begin: () => (() => void) | null };

function ActionBar({ selection, deleteTargets, recursive, duplicateGroups, selectionSize, deleteBlockedReason, drives, currentRoot, onClear, onDeleted, onMoved, mutationControl }: ActionBarProps) {
  const { t } = useLang();
  const [confirm, setConfirm] = useSelectionConfirmation<"delete" | "move" | null>(selection, null);
  const [moveDest, setMoveDest] = useState("");
  const [customDest, setCustomDest] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<string | null>(null);

  const otherDrives = drives.filter(d => d.root !== currentRoot);

  const doDelete = async () => {
    if (deleteBlockedReason || !selection.size) return;
    const release = mutationControl.begin();
    if (!release) return;
    setBusy(true);
    try {
      const r = duplicateGroups
        ? await api.diskDeleteDuplicates(duplicateGroups.map(({ hash, size, files }) => ({
            hash, size,
            keep: files.filter(f => !selection.has(f.path)).map(f => f.path),
            remove: files.filter(f => selection.has(f.path)).map(f => f.path),
          })).filter(group => group.remove.length > 0))
        : await api.diskDelete(deleteTargets ?? []);
      // A refusal (protected path, junction) or a locked file must not be
      // reported as success: show the first reason, red when nothing went.
      const reason = r.changed?.length ? `${t("diskChanged")} ${r.changed.join(", ")}` : r.errors?.[0];
      const firstErr = reason ? ` (${reason})` : "";
      setResult(`${r.deleted && !r.failed ? "✔" : "✘"} ${r.deleted} ${t("diskDeleted")}${r.failed ? `, ${r.failed} ${t("diskErrors")}${firstErr}` : ""}`);
      onDeleted();
      onClear();
    } catch (e: any) {
      setResult(`✘ ${e}`);
    } finally {
      release();
      setBusy(false);
      setConfirm(null);
    }
  };

  const doMove = async () => {
    const destination = moveDest === "custom" ? customDest : moveDest;
    if (!selection.size || !destination) return;
    const release = mutationControl.begin();
    if (!release) return;
    setBusy(true);
    try {
      const r = await api.diskMove([...selection], destination);
      const firstErr = r.errors?.[0] ? ` (${r.errors[0]})` : "";
      setResult(`${r.moved ? "✔" : "✘"} ${r.moved} ${t("diskMoved")}${r.failed ? `, ${r.failed} ${t("diskErrors")}${firstErr}` : ""}`);
      onMoved();
      onClear();
    } catch (e: any) {
      setResult(`✘ ${e}`);
    } finally {
      release();
      setBusy(false);
      setConfirm(null);
    }
  };

  if (selection.size === 0 && !result) return null;

  return (
    <div style={{
      position: "sticky", bottom: 0,
      background: "var(--card)",
      border: "1px solid var(--accent)55",
      borderRadius: 10,
      padding: "10px 16px",
      marginTop: 12,
      display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap",
      boxShadow: "0 -4px 20px #00000055",
      zIndex: 100,
    }}>
      {confirm && !result && (
        <ul className="mono" style={{ width: "100%", margin: 0, maxHeight: "20vh", overflowY: "auto", overflowWrap: "anywhere" }}>
          {[...selection].map(path => <li key={path}>{path}</li>)}
        </ul>
      )}
      {result && !busy ? (
        <>
          <span style={{ color: result.startsWith("✔") ? "var(--green)" : "var(--red)", fontWeight: 600 }}>
            {result}
          </span>
          <button className="btn small ghost" onClick={() => { setResult(null); onClear(); }}>{t("close")}</button>
        </>
      ) : confirm === "delete" ? (
        <>
          <span style={{ color: "var(--red)", fontWeight: 600 }}>
            ⚠ {selection.size} {t("diskItems")} ({fmtBytes(selectionSize)}) {t("diskConfirmDelete")} {recursive && t("diskRecursive")}
          </span>
          <button className="btn small danger" onClick={doDelete} disabled={busy || mutationControl.busy || !!deleteBlockedReason}>
            {busy ? <Spinner /> : t("diskYesDelete")}
          </button>
          <button className="btn small ghost" onClick={() => setConfirm(null)} disabled={busy}>{t("cancel")}</button>
        </>
      ) : confirm === "move" ? (
        <>
          <span style={{ fontWeight: 600 }}>{selection.size} {t("diskMoveTo")}</span>
          <select
            value={moveDest}
            onChange={e => setMoveDest(e.target.value)}
            style={{ background: "var(--input-bg)", border: "1px solid var(--border)", color: "var(--text)", borderRadius: 6, padding: "4px 8px", fontSize: 12 }}
          >
            <option value="">{t("diskSelectDrive")}</option>
            {otherDrives.map(d => (
              <option key={d.root} value={d.root}>{d.name}: ({d.freeFmt} {t("diskDriveFree")})</option>
            ))}
            <option value="custom">{t("diskCustomPath")}</option>
          </select>
          {moveDest === "custom" && (
            <CustomPathInput value={customDest} onChange={setCustomDest} />
          )}
          <button className="btn small" onClick={doMove} disabled={busy || mutationControl.busy || !moveDest || (moveDest === "custom" && !customDest)}>
            {busy ? <Spinner /> : t("diskDoMove")}
          </button>
          <button className="btn small ghost" onClick={() => setConfirm(null)} disabled={busy}>{t("cancel")}</button>
        </>
      ) : (
        <>
          <span style={{ fontWeight: 600, color: "var(--accent)" }}>
            {selection.size} {t("diskSelected")} &nbsp;·&nbsp; {fmtBytes(selectionSize)}
          </span>
          <button className="btn small ghost" style={{ borderColor: "var(--red)", color: "var(--red)" }}
            disabled={mutationControl.busy || !!deleteBlockedReason}
            onClick={() => setConfirm("delete")}>
            {t("diskDelete")}
          </button>
          <button className="btn small ghost" disabled={mutationControl.busy} onClick={() => { setConfirm("move"); setMoveDest(""); setCustomDest(""); }}>
            {t("diskMove")}
          </button>
          <button className="btn small ghost" onClick={onClear} style={{ marginLeft: "auto" }}>
            {t("diskClearSel")}
          </button>
        </>
      )}
      {deleteBlockedReason && !result && confirm !== "move" && <span role="status">{deleteBlockedReason}</span>}
    </div>
  );
}

function CustomPathInput({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const { t } = useLang();
  return (
    <input
      aria-label={t("diskPathPlaceholder")} placeholder={t("diskPathPlaceholder")}
      value={value}
      onChange={e => onChange(e.target.value)}
      style={{ background: "var(--input-bg)", border: "1px solid var(--border)", borderRadius: 6, color: "var(--text)", padding: "4px 10px", fontSize: 12, width: 180 }}
    />
  );
}

// ── Drive picker ──────────────────────────────────────────────────────────────

function DriveCard({ drive, selected, onClick }: { drive: Drive; selected: boolean; onClick: () => void }) {
  const { t } = useLang();
  const color = drive.pct > 90 ? "var(--red)" : drive.pct > 70 ? "var(--yellow)" : "var(--accent)";
  return (
    <div role="button" tabIndex={0} aria-pressed={selected} onClick={onClick}
      onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); onClick(); } }}
      style={{
      border: `1px solid ${selected ? "var(--accent)" : "var(--border)"}`,
      borderRadius: 10, padding: "12px 16px", cursor: "pointer", minWidth: 0,
      background: selected ? "var(--accent)11" : "var(--card)", transition: "border-color .15s",
    }}>
      <div style={{ fontSize: 22, fontWeight: 800, color: selected ? "var(--accent)" : undefined }}>{drive.name}:</div>
      <div className="muted" style={{ fontSize: 11, marginTop: 2 }}>{drive.totFmt} {t("diskDriveTotal")}</div>
      <BarMini pct={drive.pct} color={color} />
      <div style={{ fontSize: 12, marginTop: 8, display: "grid", gap: 6 }}>
        <div style={{ display: "flex", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
          <span>{t("diskDriveUsed")}</span><b style={{ color }}>{drive.usedFmt} ({drive.pct}%)</b>
        </div>
        <div style={{ display: "flex", justifyContent: "space-between", gap: 12, flexWrap: "wrap" }}>
          <span className="muted">{t("diskDriveFree")}</span><b>{drive.freeFmt}</b>
        </div>
      </div>
    </div>
  );
}

// ── Checkbox ──────────────────────────────────────────────────────────────────

function Chk({ checked, onChange, indeterminate = false }: { checked: boolean; onChange: () => void; indeterminate?: boolean }) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => { if (ref.current) ref.current.indeterminate = indeterminate; }, [indeterminate]);
  return (
    <input
      ref={ref}
      type="checkbox"
      checked={checked}
      onChange={onChange}
      onClick={e => e.stopPropagation()}
      onKeyDown={e => e.stopPropagation()}
      style={{ cursor: "pointer", accentColor: "var(--accent)", width: 14, height: 14, flexShrink: 0 }}
    />
  );
}

// ── Largest tab ───────────────────────────────────────────────────────────────

type LargestTabProps = { path: string; drives: Drive[]; currentRoot: string; onChanged: () => void; mutationControl: MutationControl };

function LargestTab({ path, drives, currentRoot, onChanged, mutationControl }: LargestTabProps) {
  const { t, lang } = useLang();
  const [data, setData]           = useState<LargestData | null>(null);
  const [loading, setLoading]     = useState(false);
  const [err, setErr]             = useState("");
  const [view, setView]           = useState<"files" | "folders">("files");
  const [filter, setFilter]       = useState("");
  const [sel, setSel]             = useState<Set<string>>(new Set());

  const latestScan = useRef(0);

  const load = useCallback(() => {
    const id = ++latestScan.current;
    setLoading(true);
    setSel(new Set());

    setData(null);
    setErr("");
    // Only the invocation's own result may populate a destructive file list.

    // Full result arrives when scan completes
    api.diskLargest(path, 50)
      .then(data => {
        if (data.error) throw new Error(data.error);
        if (id === latestScan.current) setData(data);
      })
      .catch((e: any) => { if (id === latestScan.current) setErr(String(e)); })
      .finally(() => {
        if (id === latestScan.current) {
          setLoading(false);
        }
      });
  }, [path]);

  useEffect(() => { load(); }, [load]);

  const filteredFiles = useMemo(() =>
    (data?.files ?? []).filter(f => !filter || f.path.toLowerCase().includes(filter.toLowerCase()) || f.ext.toLowerCase().includes(filter.toLowerCase())),
    [data, filter]);

  const filteredFolders = useMemo(() =>
    (data?.folders ?? []).filter(f => !filter || f.relPath.toLowerCase().includes(filter.toLowerCase())),
    [data, filter]);

  const items = view === "files" ? filteredFiles : filteredFolders;
  const itemPaths = items.map(i => i.path);
  const allSel  = itemPaths.length > 0 && itemPaths.every(p => sel.has(p));
  const someSel = !allSel && itemPaths.some(p => sel.has(p));

  const toggle = (path: string) =>
    setSel(s => { const n = new Set(s); n.has(path) ? n.delete(path) : n.add(path); return n; });

  const toggleAll = () =>
    setSel(allSel ? new Set() : new Set(itemPaths));

  // A selected ancestor already covers the full subtree.
  const selected = items.filter(item => sel.has(item.path));
  const roots = view === "files" ? selected : selected.filter(item =>
    !selected.some(parent => item.path.startsWith(parent.path + "\\")));
  const selSize = roots.reduce((sum, item) => sum + item.size, 0);
  const deleteTargets = roots.flatMap(item => item.deleteTarget ? [item.deleteTarget] : []);

  return (
    <div>
      {err && <div style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}
      <p className="muted" style={{ fontSize: 12 }}>{t("diskTopScope")} <code>{path}</code></p>
      {!!data?.skippedErrors && <p role="status" style={{ color: "var(--orange)", fontSize: 12 }}>
        {t("diskPartialScan").replace("{n}", String(data.skippedErrors))}
      </p>}
      {!!data?.excludedEntries && <p className="muted" style={{ fontSize: 12 }}>
        {t("diskExcludedEntries").replace("{n}", String(data.excludedEntries))}
      </p>}
      {data && (
        <div style={{ display: "flex", gap: 14, flexWrap: "wrap", marginBottom: 14 }}>
          {[[t("diskFiles"), data.fileCount.toLocaleString(lang === "de" ? "de-DE" : "en-US")], [t("diskTotalSize"), data.totalSizeFmt], ["Ø", fmtBytes(data.fileCount > 0 ? data.totalSize / data.fileCount : 0)]].map(([l, v]) => (
            <div key={l} className="stat-chip"><div className="chip-val">{v}</div><div className="chip-lbl">{l}</div></div>
          ))}
          {data.capped && <div style={{ color: "var(--yellow)", fontSize: 12, alignSelf: "center" }}>⚠ {t("diskScanCapped")}</div>}
        </div>
      )}

      <div style={{ display: "flex", gap: 8, marginBottom: 12, flexWrap: "wrap", alignItems: "center" }}>
        <button className={`btn small ${view === "files" ? "" : "ghost"}`} onClick={() => { setView("files"); setSel(new Set()); }}>{t("diskFiles")}</button>
        <button className={`btn small ${view === "folders" ? "" : "ghost"}`} onClick={() => { setView("folders"); setSel(new Set()); }}>{t("diskFolders")}</button>
        <input aria-label={t("diskFilter")} placeholder={t("diskFilter")} value={filter} onChange={e => { setFilter(e.target.value); setSel(new Set()); }}
          style={{ background: "var(--input-bg)", border: "1px solid var(--border)", borderRadius: 6, color: "var(--text)", padding: "4px 10px", fontSize: 12, width: 180 }} />
        <button className="btn small ghost" aria-label={t("diskRescan")} onClick={load} disabled={loading}>{loading ? <Spinner /> : "↻"}</button>
        {sel.size > 0 && <span style={{ color: "var(--accent)", fontSize: 12, marginLeft: 4 }}>{sel.size} {t("diskSelected")}</span>}
      </div>

      {loading && (
        <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 8, fontSize: 12, color: "var(--muted)" }}>
          <Spinner />
          <span>
            {t("diskLoading")} {path}
          </span>
        </div>
      )}

      {data && items.length === 0 && <p role="status" className="muted">{t(filter ? "diskNoFilterMatches" : "diskNoScannedFiles")}</p>}
      {/* Only completed results can be selected for actions. */}
      {view === "files" && data && (
        <div style={{ overflowY: "auto", maxHeight: 420 }}>
          <table style={{ width: "100%", borderCollapse: "collapse", fontSize: 12 }}>
            <thead>
              <tr style={{ color: "var(--muted)", borderBottom: "1px solid var(--border)" }}>
                <th scope="col" style={{ padding: "4px 8px", width: 20 }}>
                  <Chk checked={allSel} indeterminate={someSel} onChange={toggleAll} />
                </th>
                <th scope="col" style={{ textAlign: "left", padding: "4px 8px" }}>#</th>
                <th scope="col" style={{ textAlign: "left", padding: "4px 8px" }}>{t("colApp")}</th>
                <th scope="col" style={{ textAlign: "left", padding: "4px 8px" }}>Type</th>
                <th scope="col" style={{ textAlign: "right", padding: "4px 8px" }}>{t("colSize")}</th>
                <th scope="col" style={{ textAlign: "right", padding: "4px 8px" }}>{t("colDate")}</th>
              </tr>
            </thead>
            <tbody>
              {filteredFiles.map((f, i) => {
                const checked = sel.has(f.path);
                return (
                  <tr key={f.path} title={f.path}
                    style={{ borderBottom: "1px solid var(--border-subtle, #282828)", background: checked ? "var(--accent)0d" : undefined, cursor: "pointer" }}
                    onClick={() => toggle(f.path)}>
                    <td style={{ padding: "5px 8px" }}><Chk checked={checked} onChange={() => toggle(f.path)} /></td>
                    <td style={{ padding: "5px 8px", color: "var(--muted)" }}>{i + 1}</td>
                    <td style={{ padding: "5px 8px", maxWidth: 300, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {f.name}
                      <div className="mono muted" style={{ fontSize: 10, marginTop: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{f.path}</div>
                    </td>
                    <td style={{ padding: "5px 8px" }}>
                      {f.ext && <span style={{ background: "var(--card2, #2a2a2a)", borderRadius: 4, padding: "1px 6px", fontSize: 10 }}>{f.ext}</span>}
                    </td>
                    <td style={{ padding: "5px 8px", textAlign: "right", fontWeight: 600 }}>{f.sizeFmt}</td>
                    <td style={{ padding: "5px 8px", textAlign: "right", color: "var(--muted)" }}>{ts(f.modified)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}

      {/* Folders list */}
      {view === "folders" && data && (
        <div style={{ overflowY: "auto", maxHeight: 420 }}>
          {/* Select all header */}
          <div style={{ display: "flex", alignItems: "center", gap: 10, padding: "4px 10px", borderBottom: "1px solid var(--border)", color: "var(--muted)", fontSize: 11 }}>
            <Chk checked={allSel} indeterminate={someSel} onChange={toggleAll} />
            <span>{t("diskSelectAll")}</span>
            <strong>{t("diskRecursive")}</strong>
          </div>
          {filteredFolders.map((f, i) => {
            const checked = sel.has(f.path);
            return (
              <div key={f.path} title={f.path} role="button" tabIndex={0} aria-pressed={sel.has(f.path)}
                onClick={() => toggle(f.path)}
                onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(f.path); } }}
                style={{
                display: "flex", alignItems: "center", gap: 12,
                padding: "8px 10px", borderBottom: "1px solid var(--border-subtle, #282828)",
                background: checked ? "var(--accent)0d" : undefined, cursor: "pointer",
              }}>
                <Chk checked={checked} onChange={() => toggle(f.path)} />
                <span style={{ color: "var(--muted)", width: 24, textAlign: "right", fontSize: 11 }}>{i + 1}</span>
                <div style={{ flex: 1, overflow: "hidden" }}>
                  <div style={{ fontWeight: 600, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{f.name}</div>
                  <div className="mono muted" style={{ fontSize: 10, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>…\{f.relPath}</div>
                  <BarMini pct={f.pct} />
                </div>
                <div style={{ textAlign: "right", flexShrink: 0 }}>
                  <div style={{ fontWeight: 700 }}>{f.sizeFmt}</div>
                  <div className="muted" style={{ fontSize: 10 }}>{f.pct}%</div>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <ActionBar mutationControl={mutationControl}
        deleteTargets={deleteTargets}
        recursive={view === "folders"}
        deleteBlockedReason={deleteTargets.length !== roots.length || selected.length !== sel.size ? t("diskUnverified") : undefined}
        selection={sel}
        selectionSize={selSize}
        drives={drives}
        currentRoot={currentRoot}
        onClear={() => setSel(new Set())}
        onDeleted={() => { load(); onChanged(); }}
        onMoved={() => { load(); onChanged(); }}
      />
    </div>
  );
}

// ── Duplicates tab ────────────────────────────────────────────────────────────

type DuplicatesTabProps = LargestTabProps;

function DuplicatesTab({ path, drives, currentRoot, onChanged, mutationControl }: DuplicatesTabProps) {
  const { t, lang } = useLang();
  const [data, setData]       = useState<DupData | null>(null);
  const [loading, setLoading] = useState(false);
  const [err, setErr]         = useState("");
  const [open, setOpen]       = useState<string | null>(null);
  const [sel, setSel]         = useState<Set<string>>(new Set()); // selected file paths

  const latestScan = useRef(0);
  const load = async () => {
    const id = ++latestScan.current;
    setLoading(true);
    setSel(new Set());
    setData(null);
    setOpen(null);
    setErr("");
    try {
      const result = await api.diskDuplicates(path);
      if (result.error) throw new Error(result.error);
      if (id === latestScan.current) setData(result);
    } catch (e) {
      if (id === latestScan.current) setErr(String(e));
    } finally {
      if (id === latestScan.current) setLoading(false);
    }
  };

  const toggle = (p: string) => setSel(s => { const n = new Set(s); n.has(p) ? n.delete(p) : n.add(p); return n; });

  // Auto-select all non-first (copies) in a group
  const selectAllCopies = () => {
    const copies = (data?.groups ?? []).flatMap(g => g.files.slice(1).map(f => f.path));
    setSel(new Set(copies));
  };

  const selSize = useMemo(() => {
    if (!data) return 0;
    let bytes = 0;
    for (const group of data.groups) {
      for (const file of group.files) if (sel.has(file.path)) bytes += group.size;
    }
    return bytes;
  }, [sel, data]);

  return (
    <div>
      <p className="muted" style={{ fontSize: 12 }}>{t("diskDuplicateScope")}</p>
      {err && <div role="alert" style={{ color: "var(--red)", marginBottom: 10 }}>{err}</div>}
      {!data && !loading && (
        <div style={{ textAlign: "center", padding: "40px 0" }}>
          <div className="muted" style={{ marginBottom: 14 }}>{t("diskDupesMethod")}</div>
          <button className="btn" onClick={load} disabled={loading}>🔍 {t("diskScanDupes")}</button>
        </div>
      )}
      {loading && <div role="status"><Spinner /> <span className="muted">{t("diskDuplicateScanning")}</span></div>}
      {data && (
        <>
          {!!data.skippedErrors && <p role="alert" style={{ color: "var(--orange)", fontSize: 12 }}>
            {t("diskDuplicatePartial").replace("{n}", String(data.skippedErrors))}
          </p>}
          {!!data.excludedEntries && <p className="muted" style={{ fontSize: 12 }}>
            {t("diskDuplicateExcluded").replace("{n}", String(data.excludedEntries))}
          </p>}
          {data.capped && <p role="alert" style={{ color: "var(--orange)", fontSize: 12 }}>{t("diskDuplicateCapped")}</p>}
          <div style={{ display: "flex", gap: 14, flexWrap: "wrap", marginBottom: 14, alignItems: "center" }}>
            {[[t("diskDupesTitle"), data.groups.length], [t("diskDupesWasted"), data.totalWastedFmt], [t("diskDupesChecked"), data.checked.toLocaleString(lang === "de" ? "de-DE" : "en-US")]].map(([l, v]) => (
              <div key={String(l)} className="stat-chip"><div className="chip-val">{v}</div><div className="chip-lbl">{l}</div></div>
            ))}
            <button className="btn small ghost" onClick={selectAllCopies} style={{ marginLeft: 4 }}>{t("diskSelectCopies")}</button>
            <button className="btn small ghost" onClick={load} disabled={loading}>↻ {t("diskRescan")}</button>
          </div>
          {data.groups.length === 0 && <div className="muted" style={{ textAlign: "center", padding: 30 }}>✓ {t("diskNoDuplicates")}</div>}

          {data.groups.map(g => (
            <div key={g.hash} style={{ border: "1px solid var(--border)", borderRadius: 8, marginBottom: 8, overflow: "hidden" }}>
              <div style={{ display: "flex", alignItems: "center", gap: 12, padding: "10px 14px", cursor: "pointer", background: open === g.hash ? "var(--card2, #222)" : undefined }}
                onClick={() => setOpen(open === g.hash ? null : g.hash)}>
                <span style={{ fontWeight: 700, color: "var(--accent)" }}>×{g.count}</span>
                <div style={{ flex: 1 }}>
                  <div style={{ fontWeight: 600 }}>{g.files[0]?.name}</div>
                  <div className="mono muted" style={{ fontSize: 10 }}>hash: {g.hash.slice(0, 16)}</div>
                </div>
                <div style={{ textAlign: "right" }}>
                  <div style={{ fontWeight: 700 }}>{g.count} × {g.sizeFmt}</div>
                  <div className="muted" style={{ fontSize: 11 }}>{t("diskDupesWasted")}: {g.wastedFmt}</div>
                </div>
                <span className="muted">{open === g.hash ? "▲" : "▼"}</span>
              </div>

              {open === g.hash && (
                <div style={{ borderTop: "1px solid var(--border)", padding: "8px 14px" }}>
                  {g.files.map((f, i) => {
                    const checked = sel.has(f.path);
                    return (
                      <div key={f.path} role="button" tabIndex={0} aria-pressed={sel.has(f.path)}
                        onClick={() => toggle(f.path)}
                        onKeyDown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(f.path); } }}
                        style={{
                        display: "flex", alignItems: "center", gap: 10, padding: "6px 0",
                        borderBottom: i < g.files.length - 1 ? "1px solid var(--border-subtle, #282828)" : undefined,
                        background: checked ? "var(--accent)0d" : undefined, cursor: "pointer", borderRadius: 4,
                      }}>
                        <Chk checked={checked} onChange={() => toggle(f.path)} />
                        <span style={{
                          background: "var(--accent)22",
                          color: i === 0 ? "var(--accent)" : "var(--muted)",
                          borderRadius: 4, padding: "1px 6px", fontSize: 10, flexShrink: 0,
                        }}>{i === 0 ? t("diskOldest") : t("diskCopy")}</span>
                        <div className="mono" style={{ fontSize: 11, flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }} title={f.path}>{f.path}</div>
                        <div className="muted" style={{ fontSize: 10, flexShrink: 0 }}>{ts(f.modified)}</div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          ))}

        </>
      )}
      <ActionBar mutationControl={mutationControl}
        duplicateGroups={data?.groups ?? []}
        deleteBlockedReason={data?.groups.some(group => group.files.length > 0 && group.files.every(file => sel.has(file.path))) ? t("diskKeepOneCopy") : undefined}
        selection={sel}
        selectionSize={selSize}
        drives={drives}
        currentRoot={currentRoot}
        onClear={() => setSel(new Set())}
        onDeleted={() => { load(); onChanged(); }}
        onMoved={() => { load(); onChanged(); }}
      />
    </div>
  );
}

// ── Temp age tab ──────────────────────────────────────────────────────────────

const BUCKET_COLORS = ["var(--accent)", "#22b8cf", "var(--yellow)", "#f76707", "var(--red)"];

function TempTab() {
  const { t, lang } = useLang();
  const [data, setData]       = useState<TempData | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr]         = useState("");
  const load = () => { setLoading(true); setErr(""); api.diskTempAge().then(setData).catch((e: any) => setErr(String(e))).finally(() => setLoading(false)); };
  useEffect(() => { load(); }, []);

  if (loading) return <><Spinner /> <span className="muted">{t("diskScanTemp")}</span></>;
  if (err) return <div><p role="alert" style={{ color: "var(--red)" }}>{err}</p><button className="btn small ghost" onClick={load}>{t("diskRescan")}</button></div>;
  if (!data) return null;

  return (
    <div>
      <p className="muted" style={{ fontSize: 12 }}>{t("diskTempScope")}</p>
      {!!data.errors?.length && <div role="alert" style={{ color: "var(--orange)", marginBottom: 10 }}>
        {t("diskPartialScan").replace("{n}", String(data.errors.length))}
        <details><summary>{t("hwDiagDetails")}</summary>{data.errors.map((error, i) => <div key={i}>{error}</div>)}</details>
      </div>}
      <div style={{ display: "flex", gap: 14, flexWrap: "wrap", marginBottom: 14 }}>
        {[[t("diskTempTitle"), data.totalCount.toLocaleString(lang === "de" ? "de-DE" : "en-US")], [t("diskTotalSize"), data.totalSizeFmt]].map(([l, v]) => (
          <div key={String(l)} className="stat-chip"><div className="chip-val">{v}</div><div className="chip-lbl">{l}</div></div>
        ))}
        <button aria-label={t("refresh2")} className="btn small ghost" onClick={load} style={{ alignSelf: "center" }}>↻</button>
      </div>
      <div className="muted" style={{ fontSize: 11, marginBottom: 14 }}>
        {t("diskTempDirs")}: {data.dirs.join(" · ")}
      </div>
      <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
        {data.buckets.map((b, i) => (
          <div key={b.label}>
            <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 4, fontSize: 13 }}>
              <span style={{ fontWeight: 500 }}>{b.label}</span>
              <span><b>{b.count.toLocaleString(lang === "de" ? "de-DE" : "en-US")}</b><span className="muted"> {t("diskFiles2")} · </span><b style={{ color: BUCKET_COLORS[i] }}>{b.sizeFmt}</b></span>
            </div>
            <div style={{ height: 8, background: "var(--border)", borderRadius: 4 }}>
              <div style={{ height: 8, borderRadius: 4, width: `${Math.min(b.pct, 100)}%`, background: BUCKET_COLORS[i], transition: "width .4s" }} />
            </div>
          </div>
        ))}
      </div>
      <div className="muted" style={{ fontSize: 11, marginTop: 16 }}>
        ℹ {t("diskTempCleanHint")}
      </div>
    </div>
  );
}

// ─── Main Component ───────────────────────────────────────────────────────────

const DA_TABS = ["largest", "duplicates", "temp", "organize"] as const;
const DA_TAB_LABELS = { largest: "diskTabLargest", duplicates: "diskTabDuplicates", temp: "diskTabTemp", organize: "diskTabOrganize" } as const;
type DaTab = typeof DA_TABS[number];
type DiskView = { tab: DaTab; path: string; version: number };
const viewKey = (view: DiskView) => `${view.tab}:${view.path}`;

export default function DiskAnalyzer() {
  const { t } = useLang();
  const [tab, setTab]           = useState<DaTab>("largest");
  const [drives, setDrives]     = useState<Drive[]>([]);
  const [currentRoot, setRoot]  = useState("C:\\");
  const [driveErr, setDriveErr] = useState("");
  const [visitedViews, setVisitedViews] = useState<DiskView[]>([]);
  const [cacheVersion, setCacheVersion] = useState(0);
  const mutationLock = useRef(false);
  const [mutationBusy, setMutationBusy] = useState(false);
  const mutationControl: MutationControl = {
    busy: mutationBusy,
    begin: () => {
      if (mutationLock.current) return null;
      mutationLock.current = true;
      setMutationBusy(true);
      return () => {
        mutationLock.current = false;
        setMutationBusy(false);
      };
    },
  };
  const viewPath = tab === "largest" || tab === "duplicates" ? currentRoot : "";
  const activeView: DiskView = { tab, path: viewPath, version: cacheVersion };
  const activeKey = viewKey(activeView);
  const views = visitedViews.some(view => viewKey(view) === activeKey)
    ? visitedViews : [...visitedViews, activeView];

  useEffect(() => {
    setVisitedViews(previous => previous.some(view => view.tab === tab && view.path === viewPath)
      ? previous : [...previous, { tab, path: viewPath, version: cacheVersion }]);
  }, [tab, viewPath, cacheVersion]);

  const driveRequest = useRef(0);
  const refreshDrives = useCallback(() => {
    const id = ++driveRequest.current;
    setDriveErr("");
    api.diskDrives().then((d: any) => {
      if (id !== driveRequest.current) return;
      if (d.error) throw new Error(d.error);
      const list: Drive[] = d.drives ?? [];
      setDrives(list);
      if (list.length > 0) setRoot(root => list.some(drive => drive.root === root) ? root : list[0].root);
    }).catch((e: any) => { if (id === driveRequest.current) setDriveErr(String(e)); });
  }, []);
  useEffect(refreshDrives, [refreshDrives]);

  const filesChanged = (source: DiskView) => {
    // Keep the operation's own result/feedback. Invalidate other file scans,
    // including potential move destinations, lazily on their next visit.
    setCacheVersion(version => version + 1);
    setVisitedViews(previous => previous.filter(view => viewKey(view) === viewKey(source)));
    refreshDrives();
  };

  return (
    <>
      <h1 className="page-title">◉ {t("diskTitle")}</h1>
      <div className="page-sub">{t("diskSub")}</div>
      {driveErr && <div style={{ color: "var(--red)", marginBottom: 10 }}>{driveErr}</div>}
      <button className="btn small ghost" style={{ marginBottom: 10 }} disabled={mutationBusy} onClick={() => {
        setVisitedViews([]);
        setCacheVersion(version => version + 1);
        refreshDrives();
      }}>{t("diskRefreshDrives")}</button>

      {/* Drive picker */}
      {drives.length > 0 && (tab === "largest" || tab === "duplicates") && (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(min(100%, 240px), 1fr))", gap: 10, marginBottom: 14 }}>
          {drives.map(d => (
            <DriveCard
              key={d.root}
              drive={d}
              selected={currentRoot === d.root}
              onClick={() => setRoot(d.root)}
            />
          ))}
        </div>
      )}

      <div className="row" style={{ gap: 6, marginBottom: 14, flexWrap: "wrap" }}>
        {(["largest", "duplicates", "temp", "organize"] as const).map(tb => (
          <button
            key={tb}
            className={`btn small ${tab === tb ? "" : "ghost"}`}
            onClick={() => setTab(tb)}
          >
            {tb === "largest" ? `📦 ${t("diskTabLargest")}` : tb === "duplicates" ? `🗂 ${t("diskTabDuplicates")}` : tb === "temp" ? `🌡 ${t("diskTabTemp")}` : `📁 ${t("diskTabOrganize")}`}
          </button>
        ))}
      </div>

      {views.map(view => (
        <div key={`${viewKey(view)}:${view.version}`} role="region" aria-label={t(DA_TAB_LABELS[view.tab])} hidden={viewKey(view) !== activeKey}>
          {view.tab === "largest" && <LargestTab path={view.path} drives={drives} currentRoot={view.path} mutationControl={mutationControl} onChanged={() => filesChanged(view)} />}
          {view.tab === "duplicates" && <DuplicatesTab path={view.path} drives={drives} currentRoot={view.path} mutationControl={mutationControl} onChanged={() => filesChanged(view)} />}
          {view.tab === "temp" && <TempTab />}
          {view.tab === "organize" && <Organizer mutationControl={mutationControl} onChanged={() => filesChanged(view)} />}
        </div>
      ))}
    </>
  );
}
