"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const { FakeEl, fakeVault, medha, boardView, loadPlugin, suite } = require("./fake");

const { t, finish } = suite();

const fixture = path.join(__dirname, "fixtures", "night");
const text = (name) => fs.readFileSync(path.join(fixture, "medha", name), "utf8");
const at = (clock) => new Date(clock.replace(" ", "T") + ":00");
const quiet = async (fn) => {
  const report = console.error;
  console.error = () => {};
  try { return await fn(); } finally { console.error = report; }
};

async function open(settings, change) {
  const vault = fakeVault(fixture);
  if (change) change(vault);
  const { view, opened, main } = boardView(vault, settings);
  await quiet(() => view.refresh());
  return { view, vault, opened, main };
}

const nightCard = (view, now = at("2026-12-28 12:00")) => {
  const el = new FakeEl();
  view.nightCard(el, now);
  return el;
};

const { parseLoopLog, parseDigest, parseNight, nextOpening, readyRows, safeCard } = loadPlugin();

t("the loop log gives one entry per Round-end line and shrugs off garbage", () => {
  assert.deepStrictEqual(parseLoopLog(text("ran/.medha/loop-log.md")).map((r) => [r.round, r.kpi, r.delta]), [[1, "111", "0"], [2, "111", "0"], [3, "112", "+1"]]);
  assert.strictEqual(parseLoopLog(text("ran/.medha/loop-log.md"))[2].ended, "2026-12-17 02:24");
  assert.deepStrictEqual(parseLoopLog(text("broken/.medha/loop-log.md")), []);
  assert.deepStrictEqual(parseLoopLog(""), []);
});

t("a legacy digest reads its attempts, its table and what waits on you", () => {
  const d = parseDigest(text("ran/.medha/night/digest-2026-12-24.md"), "digest-2026-12-24.md");
  assert.deepStrictEqual(d, {
    date: "2026-12-24",
    attempts: 2,
    tasks: [{ slug: "fix-a", verdict: "green", pr: "https://github.com/example/ran/pull/9" }, { slug: "fix-b", verdict: "red", pr: "" }],
    waits: ["`first` ended red with no pull request"],
  });
  assert.deepStrictEqual(parseDigest(text("idle/.medha/night/digest-2026-12-24.md"), "digest-2026-12-24.md").waits, [], "nothing waits on you is empty");
  assert.strictEqual(parseDigest(text("broken/.medha/night/digest-2026-12-20.md"), "digest-2026-12-20.md").attempts, null);
});

t("a native run note reads its Attempts rows and Needs you lines", () => {
  const d = parseDigest(text("native/notes/run-night-1.md"), "run-night-1.md");
  assert.strictEqual(d.date, "2026-12-28");
  assert.strictEqual(d.attempts, 2);
  assert.deepStrictEqual(d.tasks, [
    { slug: "fix-a", verdict: "review", pr: "https://github.com/example/native/pull/9" },
    { slug: "fix-b", verdict: "blocked", pr: "" },
  ]);
  assert.deepStrictEqual(d.waits, ["Review fix-a: PR https://github.com/example/native/pull/9", "fix-b: tests | red. Fix the cause and retry."]);
});

t("ran shows its last round, the lease and the newest digest", async () => {
  const { view } = await open({ project: "ran" });
  const said = nightCard(view).texts();
  for (const want of ["round 3 · ended 2026-12-17 02:24 · kpi 112 · delta +1", "lease held by 4242", "digest 2026-12-24", "2 attempts", "fix-a", "green", "fix-b", "red"]) {
    assert.ok(said.includes(want), want + " in " + JSON.stringify(said));
  }
  assert.ok(said.includes("next 2026-12-29 02:00"));
  assert.ok(!said.includes("old-task"), "the older digest stays out");
});

t("never says the loop never ran and shows no zero", async () => {
  const { view } = await open({ project: "never" });
  const said = nightCard(view).texts();
  assert.deepStrictEqual(said, ["Night · Never", "no night window declared", "The loop has never run here."]);
});

t("idle counts the ready rows the way medha ready does", async () => {
  const { view, vault } = await open({ project: "idle" });
  const ready = JSON.parse(medha(["ready", "--project", "idle", "--json"], vault).stdout);
  assert.strictEqual(ready.length, 2);
  assert.deepStrictEqual(readyRows(view.projects.find((p) => p.slug === "idle")).map((x) => x.slug), ready.map((x) => x.slug));
  assert.ok(nightCard(view).texts().includes("idle: 0 attempts, " + ready.length + " ready"));
});

t("readyRows agrees with medha ready on an external blocker and on review rows that passed or failed", async () => {
  const vault = fakeVault(path.join(__dirname, "fixtures", "ready"));
  const { view } = boardView(vault, { project: "shapes" });
  await quiet(() => view.refresh());
  const printed = JSON.parse(medha(["ready", "--project", "shapes", "--json"], vault).stdout).map((x) => x.slug);
  assert.deepStrictEqual(printed, ["plain", "after-passed"]);
  assert.deepStrictEqual(readyRows(view.projects.find((p) => p.slug === "shapes")).map((x) => x.slug), printed);
});

t("nextOpening equals the next line of medha nightly due for seven clocks", async () => {
  const vault = fakeVault(fixture);
  const declare = (fm) => {
    const file = path.join(vault.root, "medha", "ran", "loop.md");
    const lines = fs.readFileSync(file, "utf8").split("\n").filter((l) => !/^night(-days)?:/.test(l));
    lines.splice(lines.indexOf("---", 1), 0, ...Object.entries(fm).map(([k, v]) => k + ": " + v));
    fs.writeFileSync(file, lines.join("\n"));
  };
  const cases = [
    [{ night: "01:00-05:00" }, "2026-12-14 03:00"],
    [{ night: "01:00-05:00" }, "2026-12-14 00:59"],
    [{ night: "01:00-05:00" }, "2026-12-14 01:00"],
    [{ night: "22:00-06:00" }, "2026-12-15 03:00"],
    [{ night: "22:00-06:00", "night-days": "mon-fri" }, "2026-12-20 03:00"],
    [{ night: "22:00-06:00", "night-days": "sat-mon" }, "2026-12-17 12:00"],
    [{}, "2026-12-14 23:00"],
  ];
  for (const [fm, clock] of cases) {
    declare(fm);
    const run = medha(["nightly", "due", "--project", "ran", "--now", clock], vault);
    const printed = (run.stdout.match(/^next: (.*)$/m) || [])[1] || null;
    assert.strictEqual(nextOpening(parseNight(fm), at(clock)), printed === "none" ? null : printed, JSON.stringify(fm) + " at " + clock);
  }
  assert.throws(() => parseNight({ night: "25:00-06:00" }), /expected HH:MM-HH:MM/);
  assert.throws(() => parseNight({ night: "01:00-05:00", "night-days": "mon-xyz" }), /night-days/);
});

t("broken draws its own empty states and the task list survives", async () => {
  const { view } = await open({ project: "broken", tab: "backlog" });
  const said = view.contentEl.texts();
  for (const want of ["no rounds yet", "attempts unknown", "Task alpha"]) assert.ok(said.includes(want) || said.some((x) => x.includes(want)), want);
  assert.ok(!said.some((x) => /could not be drawn/.test(x)));
});

t("a failing card shows its own error and leaves the rest of the board", async () => {
  const { view } = await open({ project: "ran", tab: "backlog" });
  view.nightBody = () => { throw new Error("boom"); };
  await quiet(() => view.render());
  const said = view.contentEl.texts();
  assert.ok(said.some((x) => /Night · Ran could not be drawn: boom/.test(x)), JSON.stringify(said));
  assert.ok(said.includes("Task first"), "the task list is still drawn");
  const parent = new FakeEl();
  await quiet(() => safeCard(view, parent, "Half", (card) => { card.createDiv({ text: "partial" }); throw new Error("late"); }));
  assert.ok(!parent.texts().includes("partial"), "a half-drawn card is discarded");
});

t("a vault with no adapter says the night files cannot be read", async () => {
  const { view } = await open({ project: "ran" }, (vault) => { vault.adapter = undefined; });
  assert.ok(view.state.ran.lock.unavailable);
  const said = nightCard(view).texts();
  assert.ok(said.includes("Night files cannot be read in this vault."));
  assert.ok(said.includes("next 2026-12-29 02:00"), "loop.md is still read through the vault");
});

t("one unreadable file names itself and the others still show", async () => {
  const { view } = await open({ project: "ran" }, (vault) => {
    const read = vault.adapter.read;
    vault.adapter.read = async (p) => { if (/loop-log/.test(p)) throw new Error("EACCES"); return read(p); };
  });
  const said = nightCard(view).texts();
  assert.ok(said.some((x) => /^loop-log could not be read: EACCES/.test(x)));
  assert.ok(said.includes("lease held by 4242"));
});

t("a legacy digest opens as text and a native one opens its note", async () => {
  const legacy = await open({ project: "ran" });
  const el = nightCard(legacy.view);
  const pre = el.find("medha-night-pre");
  assert.ok(pre.classes.has("is-hidden"));
  await el.button("Show digest").onclick();
  assert.ok(!pre.classes.has("is-hidden"));
  assert.ok(pre.texts()[0].startsWith("# Night digest 2026-12-24"));
  const native = await open({ project: "native" });
  await nightCard(native.view).button("Open digest").onclick();
  assert.strictEqual(native.opened[0].file.path, "medha/native/notes/run-night-1.md");
  assert.ok(nightCard(native.view).texts().includes("2 attempts"));
});

t("with every project shown only the ones that declare a night get a card", async () => {
  const { view } = await open({ project: "all" });
  const titles = nightCard(view).texts().filter((x) => x.startsWith("Night · "));
  assert.deepStrictEqual(titles, ["Night · Broken", "Night · Idle", "Night · Native", "Night · Ran"]);
});

finish("night tests");
