import React, { useEffect, useRef, useState } from "react";
import { api, type DnsAdapter, type FolderEvent } from "../api";
import { Card, ErrorBanner } from "../components/ui";
import { useLang } from "../i18n";
import "./windowsTools.css";

function useText() {
  const { lang } = useLang();
  return (de: string, en: string) => (lang === "de" ? de : en);
}
function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const lock = useRef(false);
  const run = async (action: () => Promise<void>) => {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(String(e));
    } finally {
      lock.current = false;
      setBusy(false);
    }
  };
  return { busy, error, run };
}
function PathInput({
  label,
  path,
  change,
  folder,
  disabled,
}: {
  label: string;
  path: string;
  change: (path: string) => void;
  folder: boolean;
  disabled: boolean;
}) {
  const l = useText();
  const op = useAction();
  return (
    <>
      <label>
        {label}
        <input
          className="input"
          value={path}
          disabled={disabled || op.busy}
          onChange={(e) => change(e.target.value)}
        />
      </label>
      <button
        className="btn small ghost"
        disabled={disabled || op.busy}
        onClick={() =>
          op.run(async () => {
            const selected = await api.toolPick(folder);
            if (selected) change(selected);
          })
        }
      >
        {l("Durchsuchen …", "Browse …")}
      </button>
      <ErrorBanner msg={op.error} />
    </>
  );
}
function FileLocks() {
  const l = useText(),
    op = useAction();
  const [path, setPath] = useState("");
  const [rows, setRows] = useState<Awaited<ReturnType<typeof api.fileLockers>> | null>(null);
  return (
    <Card title={l("Wer hält diese Datei offen?", "Which app has this file open?")}>
      <p>
        {l(
          "Windows Restart Manager ermittelt betroffene Anwendungen. Schließe die angezeigte Anwendung und prüfe erneut.",
          "Windows Restart Manager identifies affected apps. Close the listed app and check again.",
        )}
      </p>
      <PathInput
        label={l("Datei", "File")}
        folder={false}
        path={path}
        disabled={op.busy}
        change={(p) => {
          setPath(p);
          setRows(null);
        }}
      />
      <button
        className="btn"
        disabled={!path || op.busy}
        onClick={() =>
          op.run(async () => {
            setRows(null);
            setRows(await api.fileLockers(path));
          })
        }
      >
        {l("Dateisperren prüfen", "Find file locks")}
      </button>
      <ErrorBanner msg={op.error} />
      {rows &&
        (rows.length ? (
          <ul>
            {rows.map((r) => (
              <li key={r.pid}>
                {r.name} · PID {r.pid}
              </li>
            ))}
          </ul>
        ) : (
          <p>{l("Windows meldet keine Anwendung für diese Datei.", "No affected application reported.")}</p>
        ))}
    </Card>
  );
}

export function eventsCsv(rows: FolderEvent[]) {
  const cell = (s: string) => `"${(/^[\s]*[=@+\-]/.test(s) ? "'" : "") + s.replaceAll('"', '""')}"`;
  return [
    ["Time", "Event", "Path", "Message"],
    ...rows.map((r) => [r.time, r.kind, r.paths.join(" → "), r.message ?? ""]),
  ]
    .map((row) => row.map(cell).join(","))
    .join("\r\n");
}
function download(name: string, content: string, type: string) {
  const url = URL.createObjectURL(new Blob([content], { type }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}
function FolderWatch() {
  const l = useText(),
    op = useAction();
  const [path, setPath] = useState(""),
    [id, setId] = useState(""),
    [filter, setFilter] = useState(""),
    [kind, setKind] = useState("");
  const [events, setEvents] = useState<{ rows: FolderEvent[]; dropped: number }>({ rows: [], dropped: 0 });
  const [error, setError] = useState("");
  const current = useRef(""),
    mounted = useRef(false);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      if (current.current) void api.folderUnwatch(current.current).catch(console.error);
    };
  }, []);
  useEffect(() => {
    if (!id) return;
    let active = true,
      timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      try {
        const result = await api.folderEvents(id);
        if (active && current.current===id) {
          setEvents(result);
          setError("");
        }
      } catch (e) {
        if (active) setError(String(e));
      }
      if (active) timer = setTimeout(poll, 1000);
    };
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [id]);
  const rows = events.rows.filter(
    (r) => (!kind || kind === r.kind || (kind==="rename" && r.kind.startsWith("rename-"))) && r.paths.join(" ").toLowerCase().includes(filter.toLowerCase()),
  );
  return (
    <Card title={l("Dateiänderungen live", "Live file activity")}>
      <p>
        {l(
          "Beobachtet den Ordner inklusive Unterordnern. Die letzten 500 Meldungen bleiben bis zum nächsten Start sichtbar.",
          "Watch the folder and subfolders. The latest 500 events remain visible until the next start.",
        )}
      </p>
      <PathInput
        label={l("Ordner", "Folder")}
        folder
        path={path}
        change={setPath}
        disabled={!!id || op.busy}
      />
      <button
        className="btn"
        disabled={!path || op.busy}
        onClick={() =>
          op.run(async () => {
            if (id) {
              const final = await api.folderUnwatch(id);
              current.current = "";
              setId("");
              if(final)setEvents(final);
              return;
            }
            const token = await api.folderWatch(path);
            if (!mounted.current) {
              await api.folderUnwatch(token);
              return;
            }
            current.current = token;
            setError("");
            setEvents({ rows: [], dropped: 0 });
            setId(token);
          })
        }
      >
        {id ? l("Aufzeichnung stoppen", "Stop recording") : l("Überwachung starten", "Start watching")}
      </button>
      <ErrorBanner msg={op.error || error} />
      <div className="wt-row">
        <label>
          {l("Pfad filtern", "Filter path")}
          <input className="input" value={filter} onChange={(e) => setFilter(e.target.value)} />
        </label>
        <label>
          {l("Ereignis", "Event")}
          <select value={kind} onChange={(e) => setKind(e.target.value)}>
            {[
              ["", l("Alle", "All")],
              ["create", l("Erstellt", "Created")],
              ["modify", l("Geändert", "Modified")],
              ["rename", l("Umbenannt", "Renamed")],
              ["remove", l("Gelöscht", "Deleted")],
            ].map(([k, v]) => (
              <option key={k} value={k}>
                {v}
              </option>
            ))}
          </select>
        </label>
        <button
          className="btn small ghost"
          disabled={!rows.length}
          onClick={() => download("folder-events.csv", "\uFEFF" + eventsCsv(rows), "text/csv;charset=utf-8")}
        >
          CSV ({rows.length})
        </button>
      </div>
      {!!events.dropped && (
        <p>
          {l("Ältere Meldungen verworfen", "Older events discarded")}: {events.dropped}
        </p>
      )}
      <ul className="wt-events">
        {rows
          .slice()
          .reverse()
          .map((r, i) => (
            <li key={i}>
              <time>{new Date(r.time).toLocaleTimeString()}</time> <b>{r.kind}</b>{" "}
              {r.message || r.paths.join(" → ")}
            </li>
          ))}
      </ul>
    </Card>
  );
}

const presets: Record<string, [string, string]> = {
  Cloudflare: ["1.1.1.1, 1.0.0.1", "2606:4700:4700::1111, 2606:4700:4700::1001"],
  Google: ["8.8.8.8, 8.8.4.4", "2001:4860:4860::8888, 2001:4860:4860::8844"],
  Quad9: ["9.9.9.9, 149.112.112.112", "2620:fe::fe, 2620:fe::9"],
};
function DnsTools({ admin, op }: { admin: boolean; op: ReturnType<typeof useAction> }) {
  const l = useText();
  const [rows, setRows] = useState<DnsAdapter[]>([]),
    [key, setKey] = useState(""),
    [servers, setServers] = useState(""),
    [notice, setNotice] = useState("");
  const row = rows.find((r) => r.id + r.family === key);
  const refresh = async () => {
    const inventory = await api.dnsInventory();
    setRows(inventory.adapters);
    setKey((k) =>
      inventory.adapters.some((r) => r.id + r.family === k)
        ? k
        : (inventory.adapters.map((r) => r.id + r.family)[0] ?? ""),
    );
  };
  useEffect(() => {
    void op.run(refresh);
  }, []);
  const change = (mode: "set" | "reset" | "undo") =>
    op.run(async () => {
      if (!row) return;
      const values =
        mode === "undo"
          ? (row.restore ?? [])
          : mode === "set"
            ? servers
                .trim()
                .split(/[\s,;]+/)
                .filter(Boolean)
            : [];
      const describe = (v: string[]) => v.join(", ") || l("automatisch", "automatic");
      if (!window.confirm(`${row.name} (${row.family}): ${describe(row.configured)} → ${describe(values)}?`))
        return;
      setNotice("");
      try {
        await api.dnsConfigure(row, values, mode === "undo");
        setNotice(l("DNS-Konfiguration überprüft.", "DNS configuration verified."));
      } finally {
        await refresh();
      }
    });
  return (
    <Card title={l("DNS pro Netzwerkadapter", "DNS by network adapter")}>
      <fieldset disabled={op.busy}>
        <label>
          {l("Adapter und Adressfamilie", "Adapter and address family")}
          <select
            value={key}
            onChange={(e) => {
              setKey(e.target.value);
              setServers("");
              setNotice("");
            }}
          >
            {rows.map((r) => (
              <option key={r.id + r.family} value={r.id + r.family}>
                {r.name} · {r.family}
              </option>
            ))}
          </select>
        </label>
        {row && (
          <p>
            {row.configured.length ? l("Manuell", "Manual") : l("Automatisch", "Automatic")}:{" "}
            {row.servers.join(", ") || "∅"}
          </p>
        )}
        <label>
          {l("Neue DNS-Server (durch Komma getrennt)", "New DNS servers (comma separated)")}
          <input className="input" value={servers} onChange={(e) => setServers(e.target.value)} />
        </label>
        <div className="wt-row">
          {Object.entries(presets).map(([name, ips]) => (
            <button
              key={name}
              className="btn small ghost"
              disabled={!row}
              onClick={() => setServers(ips[row?.family === "IPv6" ? 1 : 0])}
            >
              {name}
            </button>
          ))}
        </div>
        <div className="wt-row">
          <button className="btn" disabled={!admin || !row || !servers.trim()} onClick={() => change("set")}>
            {l("DNS übernehmen", "Apply DNS")}
          </button>
          <button className="btn ghost" disabled={!admin || !row} onClick={() => change("reset")}>
            {l("Automatisch beziehen", "Use automatic DNS")}
          </button>
          <button className="btn ghost" disabled={!admin || !row?.restore} onClick={() => change("undo")}>
            {row?.partial
              ? l("Unterbrochene Änderung wiederherstellen", "Restore interrupted change")
              : l("Letzte Änderung zurücknehmen", "Undo last change")}
          </button>
        </div>
        <div className="wt-row">
          <button className="btn small ghost" onClick={() => op.run(refresh)}>
            {l("Neu einlesen", "Refresh")}
          </button>
          <button
            className="btn small ghost"
            disabled={!admin}
            onClick={() =>
              op.run(async () => {
                setNotice("");
                await api.dnsFlush();
                setNotice(l("DNS-Cache geleert.", "DNS cache flushed."));
              })
            }
          >
            {l("DNS-Cache leeren", "Flush DNS cache")}
          </button>
        </div>
      </fieldset>
      {!admin && (
        <p>{l("Änderungen benötigen Administratorrechte.", "Changes require administrator rights.")}</p>
      )}
      <p role="status">{notice}</p>
      <ErrorBanner msg={op.error} />
    </Card>
  );
}
function Ping() {
  const l = useText(),
    op = useAction();
  const [target, setTarget] = useState(""),
    [samples, setSamples] = useState<Awaited<ReturnType<typeof api.pingTarget>>["samples"]>([]);
  const ip = samples.find((s) => s.status === "Success")?.ip;
  return (
    <Card title="Ping">
      <label>
        {l("Hostname oder IP-Adresse", "Hostname or IP address")}
        <input
          className="input"
          value={target}
          disabled={op.busy}
          onChange={(e) => {
            setSamples([]);
            setTarget(e.target.value);
          }}
        />
      </label>
      <button
        className="btn"
        disabled={op.busy || !target.trim()}
        onClick={() =>
          op.run(async () => {
            setSamples([]);
            setSamples((await api.pingTarget(target.trim())).samples);
          })
        }
      >
        {l("Dreimal messen", "Send three pings")}
      </button>
      {samples.map((s, i) => (
        <div key={i}>
          {i + 1}. {s.status} {s.ms != null && `${s.ms} ms`} {s.ip}
        </div>
      ))}
      {ip && (
        <button
          className="btn small ghost"
          onClick={() =>
            op.run(async () => {
              await api.openPath(`https://www.shodan.io/host/${encodeURIComponent(ip)}`);
            })
          }
        >
          {ip} · Shodan ↗
        </button>
      )}
      <ErrorBanner msg={op.error} />
    </Card>
  );
}

function ShellTools({ go, admin }: { go: (id: string, target?: string) => void; admin: boolean }) {
  const l = useText(),
    op = useAction();
  const [kind, setKind] = useState("run"),
    [name, setName] = useState(""),
    [target, setTarget] = useState("");
  const [data, setData] = useState<Awaited<ReturnType<typeof api.shellRules>>>();
  const refresh = async () => setData(await api.shellRules());
  useEffect(() => {
    void op.run(refresh);
  }, []);
  return (
    <>
      <Card title={l("Eigene Explorer-Regeln", "Custom Explorer rules")}>
        <fieldset disabled={op.busy}>
          <label>
            {l("Funktion", "Action")}
            <select value={kind} onChange={(e) => setKind(e.target.value)}>
              <option value="run">{l("Win+R-Kurzbefehl", "Win+R alias")}</option>
              <option value="menu">{l("Desktop-Kontextmenü", "Desktop context menu")}</option>
              <option value="file">
                {l("EXE für dieses Konto sperren", "Block executable for this account")}
              </option>
              <option value="block">
                {l("Dateiname nur in Explorer sperren", "Block filename in Explorer only")}
              </option>
            </select>
          </label>
          <label>
            {l("Name (Buchstaben, Ziffern, - oder _)", "Name (letters, digits, - or _)")}
            <input className="input" value={name} onChange={(e) => setName(e.target.value)} maxLength={48} />
          </label>
          <PathInput
            folder={false}
            path={target}
            change={setTarget}
            disabled={op.busy}
            label={
              kind === "menu"
                ? l("Programm, Ordner oder Webadresse", "Program, folder or web URL")
                : l("Programm (.exe)", "Application (.exe)")
            }
          />
          {kind === "run" && (
            <p>
              Win+R: <code>ho-{name || "game"}</code>
            </p>
          )}
          {kind === "file" && (
            <p>
              {l(
                "Verweigert deinem Konto das Ausführen genau dieser Datei, auch aus anderen Launchern. Nur eigene EXE-Dateien außerhalb geschützter Verzeichnisse. Eine laufende App bleibt geöffnet. Zur Wiederherstellung dient die Regelliste unten.",
                "Denies this account permission to execute this file, including from other launchers. Personal executables outside protected directories only. An already running program stays open. Use the rule list below to restore.",
              )}{" "}
              {!admin && l("Administratorrechte erforderlich.", "Administrator rights required.")}
            </p>
          )}
          {kind === "block" && (
            <>
              <p>
                {l(
                  "Explorer prüft den Dateinamen. Andere Programme können die EXE weiterhin starten.",
                  "Explorer matches the file name. Other programs can still launch the executable.",
                )}{" "}
                {l("Richtlinie", "Policy")}: {data?.enabled ? l("ein", "on") : l("aus", "off")}.
              </p>
              <p>
                {l("Vorhandene Sperrliste", "Existing blocklist")}: {data?.blocked.join(", ") || "∅"}
              </p>
              <button className="btn small ghost" onClick={() => go("optimize", "explorer_blocklist_on")}>
                {l("Sperrliste aktivieren oder zurücksetzen", "Enable or revert blocklist policy")}
              </button>
            </>
          )}
          <button
            className="btn"
            disabled={!name || !target || (kind === "file" && !admin)}
            onClick={() =>
              op.run(async () => {
                if (!window.confirm(`${name}: ${target}?`)) return;
                try {
                  await api.shellRuleCreate(kind, name, target);
                  setName("");
                  setTarget("");
                } finally {
                  await refresh();
                }
              })
            }
          >
            {l("Regel anlegen", "Create rule")}
          </button>
        </fieldset>
        <ul>
          {data?.rules.map((r) => (
            <li key={r.id}>
              <b>{r.name}</b> · {r.target}{" "}
              <button
                className="btn small ghost"
                disabled={op.busy}
                onClick={() =>
                  op.run(async () => {
                    if (!window.confirm(`${l("Zurücknehmen", "Undo")}: ${r.name}?`)) return;
                    if (r.fileBlock) await api.restoreFileLaunch(r.id);
                    else await api.revertEntry(r.id);
                    await refresh();
                  })
                }
              >
                {l("Zurücknehmen", "Undo")}
              </button>
              {r.fileBlock && (
                <button
                  className="btn small ghost"
                  disabled={op.busy || !admin}
                  onClick={() =>
                    op.run(async () => {
                      const path = await api.toolPick(false);
                      if (
                        path &&
                        window.confirm(
                          `${l("Ausführen wieder erlauben", "Restore execute permission")}: ${path}?`,
                        )
                      ) {
                        await api.restoreFileLaunch(r.id, path);
                        await refresh();
                      }
                    })
                  }
                >
                  {l("Verschobene EXE wählen …", "Locate moved executable …")}
                </button>
              )}
            </li>
          ))}
        </ul>
        <ErrorBanner msg={op.error} />
      </Card>
      <Card title="PATH">
        <p>
          {l(
            "Der Windows-Editor öffnet sich mit den Rechten der App. Für den System-PATH sind Administratorrechte erforderlich.",
            "The Windows editor uses the app's permissions. Editing the system PATH requires administrator rights.",
          )}
        </p>
        <button
          className="btn ghost"
          disabled={op.busy}
          onClick={() => op.run(() => api.toolPage("environment"))}
        >
          {l("Umgebungsvariablen öffnen", "Open environment variables")} ↗
        </button>
      </Card>
    </>
  );
}
function Configuration({ go }: { go: (id: string, target?: string) => void }) {
  const l = useText();
  const options = [
    ["office_diagnostics", "Microsoft 365"],
    ["office_dashboard_off", "Office 2016"],
    ["copilot_legacy_off", "Windows Copilot"],
    ["edge_copilot_sidebar_off", "Edge Sidebar"],
    ["recall_snapshots_off", "Recall"],
    ["click_to_do_off", "Click to Do"],
    ["paint_ai_off", "Paint AI"],
    ["rtc_utc", "UTC"],
    ["repair_task_manager", "Task Manager"],
    ["repair_cmd", "CMD"],
    ["repair_control_panel", "Control Panel"],
    ["repair_regedit", "Regedit"],
  ];
  const template = JSON.stringify({ version: 1, apply: ["office_diagnostics"] }, null, 2);
  return (
    <>
      <Card title={l("Datenschutz, Hardware-Uhr und Reparatur", "Privacy, hardware clock and policy repair")}>
        <p>
          {l(
            "Öffnet den jeweiligen Schalter mit Beschreibung, aktuellem Status und Wiederherstellung.",
            "Open a catalog option to see its scope, status and undo controls.",
          )}
        </p>
        <div className="wt-row">
          {options.map(([id, label]) => (
            <button key={id} className="btn ghost" onClick={() => go("optimize", id)}>
              {label} ↗
            </button>
          ))}
        </div>
      </Card>
      <Card title={l("JSON-Automatisierung", "JSON automation")}>
        <p>
          {l(
            "Die Vorlage enthält Katalog-IDs. Erst prüfen, dann aus einem Admin-Terminal anwenden. Beim ersten Fehler stoppt der Lauf; abgeschlossene Änderungen stehen in Berichte.",
            "Templates use catalog IDs. Validate first, then apply from an administrator terminal. Execution stops at the first error; completed changes appear in Reports.",
          )}
        </p>
        <pre>{`ad-hyperoptimize.exe --list-tweaks\nad-hyperoptimize.exe --check-config config.json\nad-hyperoptimize.exe --config config.json`}</pre>
        <button className="btn ghost" onClick={() => download("config.json", template, "application/json")}>
          {l("Beispielvorlage speichern", "Save example template")}
        </button>
      </Card>
    </>
  );
}
export default function WindowsTools({
  admin,
  go,
}: {
  admin: boolean;
  go: (id: string, target?: string) => void;
}) {
  const l = useText(),
    [tab, setTab] = useState("files");
  const dns = useAction();
  return (
    <section className="windows-tools">
      <h1 className="page-title">{l("Windows-Werkzeuge", "Windows tools")}</h1>
      <nav className="wt-row" aria-label="Windows tools">
        {[
          ["files", l("Dateien", "Files")],
          ["network", l("Netzwerk", "Network")],
          ["shell", "Explorer"],
          ["config", l("Konfiguration", "Configuration")],
        ].map(([id, label]) => (
          <button
            className={`btn ${tab === id ? "" : "ghost"}`}
            key={id}
            disabled={dns.busy}
            aria-pressed={tab === id}
            onClick={() => setTab(id)}
          >
            {label}
          </button>
        ))}
      </nav>
      {tab === "files" && (
        <>
          <FileLocks />
          <FolderWatch />
        </>
      )}
      {tab === "network" && (
        <>
          <DnsTools admin={admin} op={dns} />
          <Card title={l("Hosts-Datei", "Hosts file")}>
            <button className="btn ghost" onClick={() => go("security")}>
              {l("Hosts-Einträge unter Sicherheit verwalten", "Manage hosts entries in Security")} ↗
            </button>
          </Card>
          <Ping />
        </>
      )}
      {tab === "shell" && <ShellTools go={go} admin={admin} />}
      {tab === "config" && <Configuration go={go} />}
    </section>
  );
}
