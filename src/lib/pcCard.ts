/** Content and drawing of the shareable PC card. The model is built from an
 * explicit list of fields, so nothing else from a scan can end up on it. */

export const CARD_W = 1200;
export const CARD_H = 675;

export type CardColor = "violet" | "cyan" | "green" | "red";
export const CARD_COLORS: Record<CardColor, [string, string]> = {
  violet: ["#7c5cff", "#4f8cff"],
  cyan: ["#22d3ee", "#3b82f6"],
  green: ["#3fd68f", "#14b8a6"],
  red: ["#ff617d", "#f59e0b"],
};

export type CardSpec = { label: string; value: string; sub: string };
export type CardFps = { game: string; rows: { label: string; before: string; after: string; change: string; tone: "better" | "worse" | "noise" }[] };
export type CardModel = { title: string; specs: CardSpec[]; bench: { label: string; value: string }[]; fps: CardFps | null };

export type CardLabels = {
  cores: string; storage: string; single: string; multi: string; memory: string; disk: string;
  avg: string; low: string; noise: string;
};
type FpsMetric = { metric: string; verdict: string; detail: any };

const clean = (s: unknown) => String(s ?? "")
  .replace(/\((?:R|TM|C)\)|[®™]/gi, "")
  .replace(/\s+(?:CPU\s*)?@\s*[\d.]+\s*GHz/i, "")
  .replace(/\s+\d+-Core Processor\b/i, "")
  .replace(/\s+/g, " ").trim();

export function hardwareSpecs(hw: any, labels: CardLabels): CardSpec[] {
  const specs: CardSpec[] = [];
  const { cpu = {}, gpu = {}, ram = {}, storage = {} } = hw ?? {};
  if (cpu.cores > 0) specs.push({ label: "CPU", value: clean(cpu.name), sub: labels.cores.replace("{c}", String(cpu.cores)).replace("{t}", String(cpu.threads)) });
  if (gpu.name && gpu.name !== "Unknown") specs.push({ label: "GPU", value: clean(gpu.name), sub: gpu.vramMb > 0 ? `${Math.round(gpu.vramMb / 1024) || 1} GB VRAM` : "" });
  if (ram.totalMb > 0) specs.push({ label: "RAM", value: `${Math.round(ram.totalMb / 1024)} GB ${ram.ramType ?? ""}`.trim(), sub: ram.speedMhz > 0 ? `${ram.speedMhz} MT/s` : "" });
  const drives = [storage.hasNvme ? "NVMe SSD" : storage.hasSsd && "SSD", storage.hasHdd && "HDD"].filter(Boolean).join(" + ");
  if (drives) specs.push({ label: labels.storage, value: drives, sub: "" });
  return specs;
}

/** Latest result of each benchmark. */
export function benchRows(history: any[], labels: CardLabels, lang: string) {
  const num = (n: number, digits = 0) => n.toLocaleString(lang, { maximumFractionDigits: digits });
  const last = (kind: string) => [...history].reverse().find(r => r?.kind === kind);
  const [cpu, memory, disk] = [last("cpu"), last("memory"), last("disk")];
  const rows: { label: string; value: string }[] = [];
  if (cpu) rows.push({ label: `CPU ${labels.single}`, value: `${num(cpu.singleMBs)} MB/s` }, { label: `CPU ${labels.multi}`, value: `${num(cpu.multiMBs)} MB/s` });
  if (memory) rows.push({ label: labels.memory, value: `${num(memory.copyGBs, 1)} GB/s` });
  if (disk?.seqReadMBs > 0) rows.push({ label: labels.disk, value: `${num(disk.seqReadMBs)} MB/s` });
  return rows;
}

/** Only comparisons with enough runs. A difference within noise is labelled as
 * such instead of being shown as a gain. */
export function fpsRows(game: string, metrics: FpsMetric[] | null | undefined, labels: CardLabels, lang: string): CardFps | null {
  const num = (n: number) => n.toLocaleString(lang, { maximumFractionDigits: 1 });
  const rows = (metrics ?? [])
    .filter(m => ["avgFps", "low1Fps"].includes(m.metric) && ["better", "worse", "withinNoise"].includes(m.verdict))
    .map(m => {
      const noise = m.verdict === "withinNoise";
      return {
        label: m.metric === "avgFps" ? labels.avg : labels.low,
        before: num(m.detail.before), after: num(m.detail.after),
        change: noise ? labels.noise : `${m.detail.diffPct >= 0 ? "+" : ""}${num(m.detail.diffPct)} %`,
        tone: (noise ? "noise" : m.verdict) as "better" | "worse" | "noise",
      };
    });
  return rows.length ? { game, rows } : null;
}

const FONT = '"Segoe UI", system-ui, sans-serif';

export function drawCard(ctx: CanvasRenderingContext2D, model: CardModel, color: CardColor) {
  const [a, b] = CARD_COLORS[color];
  /** Shrinks to a minimum size first, then cuts with an ellipsis. */
  const text = (s: string, x: number, y: number, size: number, opts: { weight?: number; fill?: string | CanvasGradient; max?: number; align?: CanvasTextAlign } = {}) => {
    const { weight = 400, fill = "#f4f6ff", max = CARD_W, align = "left" } = opts;
    const font = () => { ctx.font = `${weight} ${size}px ${FONT}`; };
    const smallest = size * 0.65;
    font();
    while (ctx.measureText(s).width > max && size > smallest) { size -= 1; font(); }
    if (ctx.measureText(s).width > max) {
      const chars = Array.from(s);
      while (chars.length && ctx.measureText(`${chars.join("")}…`).width > max) chars.pop();
      s = `${chars.join("").trimEnd()}…`;
    }
    ctx.textAlign = align; ctx.fillStyle = fill; ctx.fillText(s, x, y);
  };
  const panel = (x: number, y: number, w: number, h: number) => {
    ctx.beginPath(); ctx.roundRect(x, y, w, h, 18);
    ctx.fillStyle = "rgba(255,255,255,.05)"; ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,.10)"; ctx.lineWidth = 1; ctx.stroke();
  };
  const accent = ctx.createLinearGradient(0, 0, CARD_W, 0);
  accent.addColorStop(0, a); accent.addColorStop(1, b);

  ctx.clearRect(0, 0, CARD_W, CARD_H);
  ctx.fillStyle = "#0b0d14"; ctx.fillRect(0, 0, CARD_W, CARD_H);
  for (const [x, y, c] of [[120, 0, a], [1120, 675, b]] as [number, number, string][]) {
    const glow = ctx.createRadialGradient(x, y, 0, x, y, 620);
    glow.addColorStop(0, `${c}55`); glow.addColorStop(1, `${c}00`);
    ctx.fillStyle = glow; ctx.fillRect(0, 0, CARD_W, CARD_H);
  }
  ctx.fillStyle = accent; ctx.fillRect(0, 0, CARD_W, 8);
  ctx.textBaseline = "alphabetic";

  text(model.title, 56, 92, 46, { weight: 700, max: 1088 });

  // Without results below, the hardware gets the whole card.
  const lower = model.bench.length > 0 || model.fps !== null;
  const rowH = lower ? 118 : 226;
  model.specs.slice(0, 4).forEach((s, i) => {
    const x = 56 + (i % 2) * 552, y = 126 + Math.floor(i / 2) * (rowH + 16);
    const mid = y + rowH / 2;
    panel(x, y, 536, rowH);
    text(s.label.toUpperCase(), x + 24, mid - 24, 17, { weight: 700, fill: accent, max: 488 });
    text(s.value, x + 24, mid + 12, 30, { weight: 600, max: 488 });
    if (s.sub) text(s.sub, x + 24, mid + 42, 19, { fill: "#9aa3bd", max: 488 });
  });

  if (lower) {
    const y = 394, h = 210;
    const both = model.bench.length > 0 && model.fps !== null;
    const w = both ? 536 : 1088;
    if (model.bench.length) {
      panel(56, y, w, h);
      text("BENCHMARK", 80, y + 36, 17, { weight: 700, fill: accent });
      model.bench.slice(0, 4).forEach((r, i) => {
        const line = y + 74 + i * 36;
        text(r.label, 80, line, 20, { fill: "#9aa3bd", max: w * 0.5 });
        text(r.value, 56 + w - 24, line, 22, { weight: 600, align: "right", max: w * 0.4 });
      });
    }
    if (model.fps) {
      const x = both ? 608 : 56;
      panel(x, y, w, h);
      text(model.fps.game, x + 24, y + 36, 19, { weight: 700, fill: accent, max: w - 48 });
      model.fps.rows.slice(0, 2).forEach((r, i) => {
        const line = y + 72 + i * 72;
        text(r.label, x + 24, line, 18, { fill: "#9aa3bd", max: r.tone === "noise" ? w * 0.3 : w - 48 });
        text(`${r.before} → ${r.after}`, x + 24, line + 36, 32, { weight: 700, max: w * 0.55 });
        const fill = { better: "#3fd68f", worse: "#ff617d", noise: "#9aa3bd" }[r.tone];
        // The noise note is a sentence, so it gets the free space next to the label.
        if (r.tone === "noise") text(r.change, x + w - 24, line, 19, { weight: 600, fill, align: "right", max: w * 0.6 });
        else text(r.change, x + w - 24, line + 34, 28, { weight: 700, fill, align: "right", max: w * 0.33 });
      });
    }
  }

  text("AD HyperOptimize", 56, 645, 19, { weight: 600, fill: "#9aa3bd" });
}
