"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const { FakeEl, fakeVault, medha, boardView, loadPlugin, suite } = require("./fake");

const { t, finish } = suite();

const createDiv = FakeEl.prototype.createDiv;
FakeEl.prototype.createDiv = function (opts) {
  const el = createDiv.call(this, opts);
  el.attr = (opts && opts.attr) || {};
  return el;
};
FakeEl.prototype.createSvg = function (tag, opts) {
  const el = this.createDiv(opts);
  el.tag = tag;
  return el;
};
FakeEl.prototype.all = function () { return this.kids().flatMap((x) => [x, ...x.all()]); };
FakeEl.prototype.withClass = function (cls) { return this.all().filter((x) => x.classes.has(cls)); };
FakeEl.prototype.withTag = function (tag) { return this.all().filter((x) => x.tag === tag); };

const fixture = path.join(__dirname, "fixtures", "motion");
const NOW = new Date("2026-12-30T12:00:00");
const FIRST_CELL = "2026-10-12";
const LAST_CELL = "2027-01-03";
const DATED_EVENTS_IN_RANGE = 37;
const DONE_THIS_WEEK = 3;
const DONE_LAST_WEEK = 2;
const ROUND_END_LINES = 4;
const FUTURE_CELLS = 4;

const quiet = async (fn) => {
  const report = console.error;
  console.error = () => {};
  try { return await fn(); } finally { console.error = report; }
};

async function open(settings, change) {
  const vault = fakeVault(fixture);
  if (change) change(vault);
  const { view, main } = boardView(vault, settings);
  await quiet(() => view.refresh());
  return { view, vault, main };
}

const { harnessTable, lastRuns, weekly, heatmap, kpiPoints, computeMotion, parseProject } = loadPlugin();

const scoreOf = (vault, project) => {
  const run = medha(["score", project, "--by", "harness", "--json"], vault);
  assert.strictEqual(run.status, 0, run.stderr);
  return JSON.parse(run.stdout);
};
const tasksOf = (view, slug) => view.projects.find((p) => p.slug === slug).tasks;
const draw = (view, name, ...args) => {
  const el = new FakeEl();
  view[name](el, ...args);
  return el;
};

t("the harness table deep-equals medha score by harness, unknown bucket and latency included", async () => {
  const { view, vault } = await open({ project: "motion" });
  const cli = scoreOf(vault, "motion");
  assert.deepStrictEqual(harnessTable(tasksOf(view, "motion")), cli);
  assert.deepStrictEqual(view.motion.bySlug.motion.table, cli);
  const unknown = cli.find((r) => r.harness === "unknown");
  assert.deepStrictEqual([unknown.runs, unknown.done, unknown.median_latency_s], [3, 1, null]);
  assert.deepStrictEqual(cli.map((r) => r.harness), ["claude-code", "codex", "hermes", "unknown"]);
  assert.strictEqual(cli.find((r) => r.harness === "hermes").blocked, 1);
});

t("the table keeps matching the CLI for runs written in odd ways", async () => {
  const odd = (rows) => "---\ntitle: Odd\nproject: odd\nstatus: active\nrepo: example/odd\n---\n\n# Odd\n\n## Tasks\n\n" +
    rows.map(([status, ...runs], i) => "- [ ] #task owner::agent status::" + status + " priority::medium type::chore slug::o" + i + "\n  **Title:** Odd " + i + "\n" +
      runs.map((r) => "  **Run:** " + r + "\n").join("")).join("\n");
  const text = odd([
    ["done", "started 2026-12-10 09:00 · ended 2026-12-10 10:00 · harness codex extra words"],
    ["review", "started 2026-02-30 10:00 · ended 2026-03-01 10:00 · harness:hermes"],
    ["done", "started 2026-12-10 09:00 · ended 2026-12-10 09:00:30 · harness:codex"],
    ["blocked", "harness:codex · started 2026-12-10 09:00 · ended 2026-12-10 09:20", "started 2026-12-11 10:00 · ended 2026-12-11 10:10 · harness hermes:opus"],
    ["done", "ended 2026-12-10 10:00 · started 2026-12-10 09:00 · harness:codex"],
    ["done", "started 2026-12-10 09:00 UTC · ended 2026-12-10 11:30 · harness:codex"],
    ["done", "started 2026-12-10 11:00 · ended 2026-12-10 10:00 · harness:codex"],
    ["done", "started 2026-12-10 09:00 · ended 2026-12-10 09:05\n  · harness:codex"],
    ["backlog"],
    ["done", "started 2026-12-10 09:00 · harness:"],
  ]);
  const { view, vault } = await open({ project: "odd" }, (v) => {
    fs.mkdirSync(path.join(v.root, "medha", "odd"));
    fs.writeFileSync(path.join(v.root, "medha", "odd", "project.md"), text);
  });
  assert.deepStrictEqual(harnessTable(tasksOf(view, "odd")), scoreOf(vault, "odd"));
});

t("every Run line of a task is kept and a continuation joins the line above", () => {
  const p = parseProject("- [ ] #task status::done slug::a\n  **Run:** started 2026-12-01 09:00\n  · harness:codex\n  **Run:** started 2026-12-02 09:00\n", "x", "x");
  assert.deepStrictEqual(p.tasks[0].runTexts, ["started 2026-12-01 09:00 · harness:codex", "started 2026-12-02 09:00"]);
  assert.strictEqual(p.tasks[0].run.started, "2026-12-02 09:00");
});

t("the last run date of each harness is the newest dated event of its tasks", async () => {
  const { view } = await open({ project: "motion" });
  assert.deepStrictEqual(lastRuns(tasksOf(view, "motion")), { "claude-code": "2026-12-29", codex: "2026-12-30", hermes: "2026-12-28", unknown: "2026-12-30" });
});

t("done this week and last week match the hand count, with Monday as the first day", async () => {
  const { view } = await open({ project: "motion" });
  assert.deepStrictEqual(weekly(tasksOf(view, "motion"), NOW), { current: DONE_THIS_WEEK, before: DONE_LAST_WEEK, delta: DONE_THIS_WEEK - DONE_LAST_WEEK });
  assert.deepStrictEqual(weekly(tasksOf(view, "motion"), new Date("2026-12-27T23:59:00")), { current: DONE_LAST_WEEK, before: 0, delta: DONE_LAST_WEEK });
  assert.deepStrictEqual(weekly(tasksOf(view, "motion"), new Date("2026-12-28T00:00:00")), { current: DONE_THIS_WEEK, before: DONE_LAST_WEEK, delta: 1 });
});

t("the heatmap has 84 Monday-aligned cells that sum to the dated events in range", async () => {
  const { view } = await open({ project: "motion" });
  const heat = heatmap(tasksOf(view, "motion"), NOW);
  assert.strictEqual(heat.cells.length, 84);
  assert.deepStrictEqual([heat.cells[0].date, heat.cells[83].date], [FIRST_CELL, LAST_CELL]);
  assert.strictEqual(heat.total, DATED_EVENTS_IN_RANGE);
  assert.strictEqual(heat.cells.reduce((sum, c) => sum + c.count, 0), DATED_EVENTS_IN_RANGE);
  assert.strictEqual(heat.cells.filter((c) => c.future).length, FUTURE_CELLS);
  const at = (date) => heat.cells.find((c) => c.date === date);
  assert.deepStrictEqual([at("2026-12-29").count, at("2026-12-30").count, at("2026-12-15").count, at("2026-12-28").count, at("2026-10-13").count], [3, 3, 2, 1, 0]);
  assert.deepStrictEqual([at("2026-12-29").level, at("2026-12-15").level, at("2026-12-28").level, at("2026-10-13").level], [4, 3, 2, 0]);
  assert.strictEqual(at("2026-10-11"), undefined);
});

t("the heat card draws 84 cells, a five step legend and a hover for every day", async () => {
  const { view } = await open({ project: "motion" });
  view.motion = computeMotion(view.projects, view.state, NOW);
  const el = new FakeEl();
  view.motionCards(el);
  const cells = el.withClass("medha-heat").flatMap((grid) => grid.withClass("medha-heat-cell"));
  assert.strictEqual(cells.length, 84);
  assert.ok(cells.every((c) => c.attr.title));
  assert.strictEqual(cells.find((c) => c.attr.title.startsWith("2026-12-15")).attr.title, "2026-12-15 · 2 events");
  assert.strictEqual(cells.find((c) => c.attr.title.startsWith("2026-12-28")).attr.title, "2026-12-28 · 1 event");
  assert.strictEqual(el.withClass("medha-heat-legend")[0].withClass("medha-heat-cell").length, 5);
  assert.ok(el.texts().includes("37 run events"));
});

t("the harness card lists every bucket with its pass rate and median", async () => {
  const { view } = await open({ project: "motion" });
  view.motion = computeMotion(view.projects, view.state, NOW);
  const rows = draw(view, "motionCards").withClass("medha-tr").filter((r) => !r.classes.has("is-head")).map((r) => r.texts());
  assert.deepStrictEqual(rows, [
    ["claude-code", "7", "6", "86%", "1", "0", "1h", "2026-12-29"],
    ["codex", "6", "5", "83%", "1", "0", "30m", "2026-12-30"],
    ["hermes", "4", "3", "75%", "0", "1", "2h", "2026-12-28"],
    ["unknown", "3", "1", "33%", "0", "0", "–", "2026-12-30"],
  ]);
});

t("the KPI chart has one dot per Round-end line and reads no rounds yet without a log", async () => {
  const { view } = await open({ project: "all" });
  const text = fs.readFileSync(path.join(fixture, "medha", "motion", ".medha", "loop-log.md"), "utf8");
  assert.strictEqual(text.split("\n").filter((l) => l.startsWith("**Round-end:**")).length, ROUND_END_LINES);
  assert.strictEqual(view.motion.bySlug.motion.points.length, ROUND_END_LINES);
  const all = draw(view, "motionCards");
  assert.strictEqual(all.withTag("circle").length, ROUND_END_LINES);
  assert.strictEqual(all.withTag("polyline")[0].attr.points.split(" ").length, ROUND_END_LINES);
  assert.ok(all.texts().includes("Motion · round 4 · kpi 104 · +3"));
  const bare = await open({ project: "dateless" });
  const said = draw(bare.view, "motionCards");
  assert.ok(said.texts().includes("no rounds yet"));
  assert.strictEqual(said.withTag("circle").length, 0);
});

t("dateless renders an all-zero grid and no rounds without a throw", async () => {
  const { view } = await open({ project: "dateless" });
  const m = view.motion.bySlug.dateless;
  assert.strictEqual(m.heat.cells.length, 84);
  assert.ok(m.heat.cells.every((c) => c.count === 0 && c.level === 0));
  assert.deepStrictEqual(m.weekly, { current: 0, before: 0, delta: 0 });
  assert.deepStrictEqual(m.table.map((r) => [r.harness, r.runs, r.median_latency_s]), [["unknown", 3, null]]);
  assert.deepStrictEqual(m.points, []);
  const said = draw(view, "motionCards").texts();
  assert.ok(said.includes("0 run events") && said.includes("no rounds yet"));
  assert.ok(!said.some((x) => /could not be drawn/.test(x)));
});

t("kpiPoints keeps one point per round and drops a kpi that is not a number", () => {
  const rounds = [{ round: 1, ended: "a", kpi: "100", delta: "0" }, { round: 2, ended: "b", kpi: "n/a", delta: "?" }, { round: 3, ended: "c", kpi: "98.5", delta: "-1.5" }];
  assert.deepStrictEqual(kpiPoints(rounds).map((p) => [p.round, p.kpi]), [[1, 100], [3, 98.5]]);
  assert.deepStrictEqual(kpiPoints([]), []);
});

t("the progress card draws a donut per project and the weekly line from the cache", async () => {
  const { view } = await open({ project: "all" });
  view.motion = computeMotion(view.projects, view.state, NOW);
  const el = draw(view, "progressCard");
  const rings = el.withClass("medha-donut");
  assert.strictEqual(rings.length, 2);
  const motion = rings[1].attr;
  assert.ok(/^background:conic-gradient\(.*var\(--color-green\)/.test(motion.style), motion.style);
  assert.strictEqual(motion.title, "1 backlog · 1 in-progress · 2 review · 15 done");
  assert.ok(el.texts().includes("done this week 3 (+1)"));
  view.motion = null;
  assert.ok(!draw(view, "progressCard").texts().some((x) => x.startsWith("done this week")));
});

t("paint only draws what refresh cached and reads no file", async () => {
  const { view, vault } = await open({ project: "motion" });
  view.motion.all.heat.total = 999;
  view.motion.bySlug.motion.heat.total = 999;
  const reads = [];
  for (const name of ["cachedRead", "read"]) vault[name] = async (...a) => reads.push(a);
  vault.adapter.read = vault.adapter.exists = vault.adapter.list = async (...a) => reads.push(a);
  const el = new FakeEl();
  view.paint(el);
  assert.ok(el.texts().includes("999 run events"));
  assert.deepStrictEqual(reads, []);
});

t("a failure computing the stats leaves the board and the other cards alone", async () => {
  const { view } = await open({ project: "motion" });
  view.plugin.loadProjects = async () => Object.assign([{ slug: "x", name: "x", status: "active", tasks: [{ get status() { throw new Error("boom"); }, runTexts: [] }] }], { failed: [] });
  await quiet(() => view.refresh());
  assert.strictEqual(view.motion, null);
  assert.ok(draw(view, "motionCards").texts().includes("Motion could not be computed."));
  view.motion = {};
  assert.ok((await quiet(() => draw(view, "motionCards"))).texts().some((x) => /Motion could not be computed|could not be drawn/.test(x)));
});

finish("motion tests");
