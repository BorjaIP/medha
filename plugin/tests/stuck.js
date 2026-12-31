"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const { FakeEl, fakeVault, medha, boardView, loadPlugin, suite } = require("./fake");

const { t, finish } = suite();

const fixture = path.join(__dirname, "fixtures", "stuck");
const NOW = "2026-12-28 22:00";
const at = (clock) => new Date(clock.replace(" ", "T") + ":00");
const copied = [];
Object.defineProperty(globalThis, "navigator", { value: { clipboard: { writeText: async (text) => copied.push(text) } }, configurable: true });
const quiet = async (fn) => {
  const report = console.error;
  console.error = () => {};
  try { return await fn(); } finally { console.error = report; }
};
const flat = (el) => el.kids().flatMap((k) => [k, ...flat(k)]);

async function open(settings, vault = fakeVault(fixture)) {
  const { view, opened, main } = boardView(vault, settings);
  await quiet(() => view.refresh());
  return { view, vault, opened, main };
}

const board = (view) => view.projects.find((p) => p.slug === "board");
const row = (view, slug) => board(view).tasks.find((x) => x.slug === slug);
const card = (view, tasks) => {
  const el = new FakeEl();
  view.stuckCard(el, tasks, at(NOW));
  return el;
};
const file = (vault, name, project = "board") => path.join(vault.root, "medha", project, name);
const bytes = (vault, name, project) => fs.readFileSync(file(vault, name, project));
const cli = (vault, slug, reason, clock = NOW, project) => {
  const run = medha(["--now", clock, "done", file(vault, "project.md", project), slug, "--release", reason], vault);
  assert.strictEqual(run.status, 0, run.stderr);
};

const { stuckRows, releaseTask, appendReleased } = loadPlugin();

t("each fixture row gets exactly its reason and its action, and fresh is absent", async () => {
  const { view } = await open({ project: "board" });
  const got = stuckRows(board(view).tasks, at(NOW)).map((r) => [r.task.slug, r.action, r.reason]);
  assert.deepStrictEqual(got, [
    ["merged-pr", "close", "merged: PR #101"],
    ["closed-pr", "release", "closed: PR #102"],
    ["stale-review", "reopen", "stale: in review, last activity 3d ago"],
    ["stale-no-branch", "release", "stuck: no branch and no PR, last activity 3d ago"],
    ["stale-branch", "release", "stale: last activity 3d ago"],
  ]);
  assert.deepStrictEqual(stuckRows(board(view).tasks, at("2026-12-26 21:00")).map((r) => r.task.slug), ["merged-pr", "closed-pr"]);
});

t("a merged word that is not next to the PR, or is negated, claims nothing", () => {
  const task = (trace) => ({ slug: "x", project: "p", status: "in-progress", run: { started: "2026-12-28 20:00" }, trace: { prs: ["5"], pr: "5" }, traceText: trace });
  assert.deepStrictEqual(stuckRows([task("PR #5 not merged yet")], at(NOW)), []);
  assert.deepStrictEqual(stuckRows([task("PR #5 opened · a different change merged")], at(NOW)), []);
  assert.strictEqual(stuckRows([task("PR #5 merged")], at(NOW))[0].action, "close");
});

t("the card lists the entries, disables nothing without a lease and says nothing is stuck for a calm project", async () => {
  const { view } = await open({ project: "board" });
  const el = card(view, board(view).tasks);
  const said = el.texts();
  for (const want of ["Not moving", "merged: PR #101", "closed: PR #102", "Task stale-review"]) assert.ok(said.includes(want), want);
  assert.ok(!said.includes("Task fresh") && !said.includes("nothing is stuck"));
  const releases = flat(el).filter((x) => x.said[0] === "Release");
  assert.strictEqual(releases.length, 3);
  assert.ok(releases.every((b) => !b.disabled));
  const calm = await open({ project: "calm" });
  assert.deepStrictEqual(card(calm.view, calm.view.projects.find((p) => p.slug === "calm").tasks).texts(), ["Not moving", "nothing is stuck"]);
});

t("close and reopen copy a command the CLI knows how to parse", async () => {
  const { view, vault } = await open({ project: "board" });
  const el = card(view, board(view).tasks);
  await el.button("Copy close command").onclick();
  await el.button("Copy reopen command").onclick();
  assert.deepStrictEqual(copied, [
    'medha done --project board merged-pr --merged 101 --lesson "<lesson>"',
    'medha done --project board stale-review --reopen "<reason>"',
  ]);
  const help = medha(["done", "--help"], vault).stdout;
  for (const flag of new Set(copied.flatMap((c) => c.match(/--[a-z]+/g)))) assert.ok(help.includes(flag), flag + " is in medha done --help");
});

t("release reproduces medha done --release byte for byte, project note and log", async () => {
  const a = await open({ project: "board" });
  const b = fakeVault(fixture);
  const reasons = { "closed-pr": "r", "stale-no-branch": "wait <branch-name> then retry", "stale-branch": "r" };
  for (const [slug, reason] of Object.entries(reasons)) {
    await quiet(() => a.view.releaseRow(row(a.view, slug), reason, at(NOW)));
    cli(b, slug, reason);
  }
  for (const name of ["project.md", "logs/2026-12.md"]) assert.ok(bytes(a.vault, name).equals(bytes(b, name)), name + " differs");
  const text = bytes(a.vault, "project.md").toString();
  assert.ok(text.includes("  **Run:** started 2026-12-27 11:00 · ended 2026-12-28 22:00 · branch task/closed-pr · harness claude-code:sonnet · released"));
  assert.ok(text.includes("  **Note:** Released: wait `<branch-name>` then retry"));
  assert.ok(bytes(a.vault, "logs/2026-12.md").toString().endsWith("- 2026-12-28 22:00 · released · stale-branch · r\n"));
});

t("release matches the CLI on CRLF files and when the month has no log yet", async () => {
  const crlf = (vault) => fs.writeFileSync(file(vault, "project.md"), bytes(vault, "project.md").toString().replace(/\n/g, "\r\n"));
  const a = fakeVault(fixture);
  const b = fakeVault(fixture);
  crlf(a);
  crlf(b);
  const { view } = await open({ project: "board" }, a);
  await quiet(() => view.releaseRow(row(view, "closed-pr"), "r", at(NOW)));
  cli(b, "closed-pr", "r");
  assert.ok(bytes(a, "project.md").equals(bytes(b, "project.md")), "CRLF project.md differs");
  assert.ok(bytes(a, "logs/2026-12.md").equals(bytes(b, "logs/2026-12.md")), "CRLF-free log differs");
  const c = await open({ project: "board" });
  const d = fakeVault(fixture);
  c.vault.create = async (p, text) => fs.writeFileSync(path.join(c.vault.root, p), text);
  await quiet(() => c.view.releaseRow(row(c.view, "stale-branch"), "r", at("2027-01-02 09:30")));
  cli(d, "stale-branch", "r", "2027-01-02 09:30");
  for (const name of ["project.md", "logs/2027-01.md"]) assert.ok(bytes(c.vault, name).equals(bytes(d, name)), name + " differs");
  assert.strictEqual(appendReleased(null, "2027-01", "x", "r", "2027-01-02 09:30"), "# Log 2027-01\n\n- 2027-01-02 09:30 · released · x · r\n");
});

t("a lease makes release throw before writing, and the card disables it with the reason", async () => {
  const vault = fakeVault(fixture);
  fs.mkdirSync(path.join(vault.root, "medha", "board", ".medha"));
  fs.writeFileSync(file(vault, ".medha/run.lock"), "4242\n");
  const { view } = await open({ project: "board" }, vault);
  const before = [bytes(vault, "project.md"), bytes(vault, "logs/2026-12.md")];
  await assert.rejects(() => view.releaseRow(row(view, "closed-pr"), "r", at(NOW)), /holds the lease/);
  assert.ok(bytes(vault, "project.md").equals(before[0]) && bytes(vault, "logs/2026-12.md").equals(before[1]));
  const el = card(view, board(view).tasks);
  assert.ok(flat(el).filter((x) => x.said[0] === "Release").every((b) => b.disabled === true));
  assert.ok(el.texts().includes("the night holds the lease"));
  assert.ok(!el.button("Copy close command").disabled, "copying a command needs no lease");
});

t("release refuses what the CLI refuses, a changed row, and a reason that names a credential", async () => {
  const { view, vault } = await open({ project: "board" });
  const before = bytes(vault, "project.md");
  const text = before.toString();
  assert.throws(() => releaseTask(text, "stale-review", "r", NOW), /cannot be released: it is review/);
  assert.throws(() => releaseTask(text, "finished", "r", NOW), /it is done/);
  assert.throws(() => releaseTask(text, "nope", "r", NOW), /Task not found/);
  assert.throws(() => releaseTask(text, "closed-pr", "  ", NOW), /needs a reason/);
  assert.throws(() => releaseTask(text, "closed-pr", "see .env", NOW), /credential/);
  assert.throws(() => releaseTask(text, "closed-pr", "r", NOW, "review"), /row changed/);
  await assert.rejects(() => view.releaseRow(Object.assign({}, row(view, "closed-pr"), { status: "review" }), "r", at(NOW)), /row changed/);
  await assert.rejects(() => view.releaseRow(row(view, "stale-review"), "r", at(NOW)), /cannot be released/);
  assert.ok(bytes(vault, "project.md").equals(before), "nothing was written");
});

t("a project with no logs folder gets the folder and the same bytes as medha done --release", async () => {
  const a = fakeVault(fixture);
  const b = fakeVault(fixture);
  const made = [];
  a.createFolder = async (p) => { made.push(p); fs.mkdirSync(path.join(a.root, p)); };
  a.create = async (p, text) => fs.writeFileSync(path.join(a.root, p), text);
  assert.ok(!fs.existsSync(file(a, "logs", "nolog")), "the fixture has no logs folder");
  const { view } = await open({ project: "nolog" }, a);
  await quiet(() => view.releaseRow(view.projects.find((p) => p.slug === "nolog").tasks[0], "r", at(NOW)));
  cli(b, "closed-pr", "r", NOW, "nolog");
  assert.deepStrictEqual(made, ["medha/nolog/logs"]);
  for (const name of ["project.md", "logs/2026-12.md"]) assert.ok(bytes(a, name, "nolog").equals(bytes(b, name, "nolog")), name + " differs");
  assert.ok(bytes(a, "logs/2026-12.md", "nolog").toString().endsWith("- 2026-12-28 22:00 · released · closed-pr · r\n"));
});

t("a reference with a dot or a parenthesis neither throws nor over-matches", () => {
  const task = (pr, trace) => ({ slug: "x", project: "p", status: "in-progress", run: { started: "2026-12-28 20:00" }, trace: { prs: [pr], pr }, traceText: trace });
  const classify = (pr, trace) => stuckRows([task(pr, trace)], at(NOW)).map((r) => r.action);
  assert.deepStrictEqual(classify("101", "PR #101 merged"), ["close"]);
  assert.deepStrictEqual(classify("10.1(", "PR #10.1( merged"), ["close"]);
  assert.deepStrictEqual(classify("1.1", "PR #101 merged"), []);
  assert.deepStrictEqual(classify("1+", "PR #111 closed"), []);
});

finish("plugin stuck.js");
