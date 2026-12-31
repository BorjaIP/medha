const HEAT_DAYS = 84;
const DONUT = [["backlog", "var(--text-faint)"], ["in-progress", "var(--color-blue)"], ["review", "var(--color-orange)"], ["done", "var(--color-green)"]];

const pad2 = (n) => String(n).padStart(2, "0");
const dayKey = (d) => d.getFullYear() + "-" + pad2(d.getMonth() + 1) + "-" + pad2(d.getDate());
const dayShift = (d, by) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + by);
const mondayOf = (d) => dayShift(d, -((d.getDay() + 6) % 7));

function harnessOf(text) {
  for (const field of text.split(" · ")) {
    const spec = field.startsWith("harness ") || field.startsWith("harness:") ? field.slice(8) : null;
    if (spec === null) continue;
    const kind = spec.includes(":") ? spec.slice(0, spec.indexOf(":")) : spec;
    if (!/\s/.test(kind)) return kind;
  }
  return null;
}

function stampAfter(value, word) {
  const at = value.indexOf(word);
  if (at < 0) return null;
  const rest = value.slice(at + word.length);
  const cut = rest.indexOf(" · ");
  return (cut < 0 ? rest : rest.slice(0, cut)).trim().split(/\s+/).slice(0, 2).join(" ");
}

function stampSeconds(stamp) {
  const m = String(stamp).match(/^(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d)$/);
  if (!m) return null;
  const [y, mo, d, h, mi] = m.slice(1).map(Number);
  const at = new Date(Date.UTC(y, mo - 1, d, h, mi));
  const same = at.getUTCFullYear() === y && at.getUTCMonth() === mo - 1 && at.getUTCDate() === d && at.getUTCHours() === h && at.getUTCMinutes() === mi;
  return same ? at.getTime() / 1000 : null;
}

function runFacts(t) {
  let harness = "unknown";
  let latency = null;
  for (const value of t.runTexts || []) {
    const named = harnessOf(value);
    if (named !== null) harness = named;
    const start = stampSeconds(stampAfter(value, "started "));
    const end = stampSeconds(stampAfter(value, "ended "));
    if (start !== null && end !== null) latency = end - start;
  }
  return { harness, latency };
}

function harnessTable(tasks) {
  const rows = new Map();
  for (const t of tasks) {
    const { harness, latency } = runFacts(t);
    if (!rows.has(harness)) rows.set(harness, { runs: 0, done: 0, review: 0, blocked: 0, latency: [] });
    const row = rows.get(harness);
    row.runs++;
    if (["done", "review", "blocked"].includes(t.status)) row[t.status]++;
    if (latency !== null) row.latency.push(latency);
  }
  return [...rows.keys()].sort().map((harness) => {
    const row = rows.get(harness);
    const sorted = row.latency.slice().sort((a, b) => a - b);
    return {
      harness,
      runs: row.runs,
      done: row.done,
      review: row.review,
      blocked: row.blocked,
      pass_rate: row.done / row.runs,
      median_latency_s: sorted.length ? sorted[Math.floor(sorted.length / 2)] : null
    };
  });
}

function runDays(t) {
  return (t.runTexts || []).flatMap((text) => {
    const run = parseRun(text);
    return [run.started, run.ended].filter(Boolean).map((stamp) => stamp.slice(0, 10));
  });
}

function lastRuns(tasks) {
  const last = {};
  for (const t of tasks) {
    const harness = runFacts(t).harness;
    for (const day of runDays(t)) if (day > (last[harness] || "")) last[harness] = day;
  }
  return last;
}

function weekly(tasks, now) {
  const start = mondayOf(now);
  const prev = dayShift(start, -7);
  const next = dayShift(start, 7);
  let current = 0;
  let before = 0;
  for (const t of tasks) {
    const at = t.status === "done" ? toDate(t.run.ended) : null;
    if (!at) continue;
    if (at >= start && at < next) current++;
    else if (at >= prev && at < start) before++;
  }
  return { current, before, delta: current - before };
}

function heatmap(tasks, now) {
  const counts = {};
  for (const t of tasks) for (const day of runDays(t)) counts[day] = (counts[day] || 0) + 1;
  const first = dayShift(mondayOf(now), -(HEAT_DAYS - 7));
  const today = dayKey(now);
  const cells = [];
  for (let i = 0; i < HEAT_DAYS; i++) {
    const date = dayKey(dayShift(first, i));
    cells.push({ date, count: counts[date] || 0, future: date > today, level: 0 });
  }
  const max = Math.max(...cells.map((c) => c.count));
  for (const c of cells) c.level = c.count ? Math.ceil((4 * c.count) / max) : 0;
  return { cells, max, total: cells.reduce((sum, c) => sum + c.count, 0) };
}

function kpiPoints(rounds) {
  return rounds.map((r) => ({ round: r.round, kpi: parseFloat(r.kpi), delta: r.delta, ended: r.ended })).filter((p) => Number.isFinite(p.kpi));
}

function donut(tasks) {
  const stops = [];
  const parts = [];
  let at = 0;
  for (const [status, color] of DONUT) {
    const n = tasks.filter((t) => t.status === status).length;
    parts.push(n + " " + status);
    if (!n) continue;
    const to = at + (100 * n) / tasks.length;
    stops.push(color + " " + at + "% " + to + "%");
    at = to;
  }
  if (at < 99.999) stops.push("var(--background-modifier-border) " + at + "% 100%");
  return { css: "conic-gradient(" + stops.join(", ") + ")", title: parts.join(" · ") };
}

function computeMotion(projects, state, now) {
  const stats = (tasks) => ({ weekly: weekly(tasks, now), heat: heatmap(tasks, now), table: harnessTable(tasks), last: lastRuns(tasks), donut: donut(tasks) });
  const motion = { all: stats(projects.flatMap((p) => p.tasks)), bySlug: {} };
  for (const p of projects) {
    const log = ((state || {})[p.slug] || {}).log;
    motion.bySlug[p.slug] = Object.assign(stats(p.tasks), { points: kpiPoints(parseLoopLog((log && log.text) || "")) });
  }
  return motion;
}

Object.assign(module.exports, { harnessTable, lastRuns, weekly, heatmap, kpiPoints, donut, computeMotion });
