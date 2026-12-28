"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const Module = require("module");

const notices = [];
const loadModule = Module._load;
Module._load = function (request, ...rest) {
  if (request !== "obsidian") return loadModule.call(this, request, ...rest);
  class Notice { constructor(text) { notices.push(text); } }
  return { Plugin: class {}, ItemView: class {}, PluginSettingTab: class {}, Setting: class {}, Modal: class {}, Notice, addIcon() {}, setIcon() {} };
};
const MedhaPlugin = require("../plugin/main.js");
const { BoardView, parseProject, summarize, sortTasks, waiting, noteRows, noteTitle } = require("../plugin/main.js");
const { t, finish } = require("./plugin-harness");

const NOTES = "medha/atlas/notes";

t("noteRows lists a note with its title taken from the file name", () => {
  const rows = noteRows([NOTES + "/auth-token-lifecycle.md"], NOTES);
  assert.deepStrictEqual(rows, [{ path: NOTES + "/auth-token-lifecycle.md", title: "Auth token lifecycle", folder: "" }]);
  assert.strictEqual(noteTitle("sync_engine.md"), "Sync engine");
});

t("noteRows shows a nested note by its folder, sorted under the flat ones", () => {
  const rows = noteRows([NOTES + "/adr/change-log.md", NOTES + "/glossary.md"], NOTES);
  assert.deepStrictEqual(rows.map((r) => [r.title, r.folder]), [["Glossary", ""], ["Change log", "adr"]]);
  assert.strictEqual(rows[1].path, NOTES + "/adr/change-log.md", "the row keeps the path the board opens");
});

t("noteRows renders nothing for an empty folder or files outside it", () => {
  assert.deepStrictEqual(noteRows([], NOTES), []);
  assert.deepStrictEqual(noteRows(["medha/atlas/project.md", "medha/other/notes/x.md", NOTES + "/raw.txt"], NOTES), []);
  assert.deepStrictEqual(noteRows(["medha/atlas/notes-archive/old.md"], NOTES), [], "a sibling folder with a shared prefix is not notes/");
});

t("noteRows only keeps the project the prefix belongs to", () => {
  const rows = noteRows([NOTES + "/a.md", "medha/zeus/notes/b.md", "medha/zeus/notes/deep/c.md"], "medha/zeus/notes/");
  assert.deepStrictEqual(rows.map((r) => r.title), ["B", "C"]);
  assert.strictEqual(rows[1].folder, "deep");
});

t("a backlog task with an open run stays in backlog and carries the open-run flag", () => {
  const text = [
    "---", "title: T", "project: t", "---", "",
    "## Tasks", "",
    "- [ ] #task owner::agent status::backlog priority::high type::chore slug::lagging",
    "  **Title:** Lagging",
    "  **Run:** started 2026-12-10 10:00 · agent claude-code",
    "",
    "- [ ] #task owner::agent status::done priority::high type::chore slug::closed",
    "  **Title:** Closed",
    "  **Run:** started 2026-12-10 09:00 · ended 2026-12-10 09:30",
    "",
    "- [ ] #task owner::agent status::wip priority::high type::chore slug::unknown",
    "  **Title:** Unknown",
    "",
  ].join("\n");
  const p = parseProject(text, "t", "medha/t/project.md");
  const by = Object.fromEntries(p.tasks.map((x) => [x.slug, x.status]));
  assert.strictEqual(by.lagging, "backlog");
  assert.strictEqual(p.tasks.find((x) => x.slug === "lagging").openRun, true);
  assert.strictEqual(p.tasks.find((x) => x.slug === "closed").openRun, undefined);
  assert.strictEqual(by.closed, "done");
  assert.strictEqual(by.unknown, "backlog", "a token outside STATUSES falls back instead of vanishing");
  assert.strictEqual(summarize([p]).byStatus["in-progress"], 0);
});

t("a review task says how long it has waited", () => {
  const now = new Date(2026, 11, 10, 12, 0);
  assert.strictEqual(waiting("2026-12-07 12:00", now), "waiting 3d");
  assert.strictEqual(waiting("2026-12-10 10:00", now), "waiting 2h");
  assert.strictEqual(waiting("", now), "");
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(src, /t\.status === "review" \? waiting\(/, "the Review tab row shows the wait");
  assert.match(src, /r\.createSpan\(\{ cls: "medha-when", text: waiting\(/, "the review card shows the wait");
});

t("the in-progress card names the agent", () => {
  const text = "## Tasks\n\n" +
    "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::a\n" +
    "  **Title:** A\n" +
    "  **Run:** started 2026-12-10 09:00 · agent claude-code\n\n" +
    "- [ ] #task owner::agent status::in-progress priority::low type::chore slug::b\n" +
    "  **Title:** B\n" +
    "  **Run:** started 2026-12-10 10:00 · agent codex\n";
  const p = parseProject(text, "t", "medha/t/project.md");
  assert.deepStrictEqual(summarize([p]).agents, ["claude-code", "codex"]);
  const js = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(js, /" in progress" \+ running/, "the card names the agents beside the count");
  const css = fs.readFileSync(path.join(__dirname, "..", "plugin", "styles.css"), "utf8");
  assert.match(css, /\.medha-chip\.is-agent \{[^}]*background:/, "the agent chip is tinted, not grey");
});

t("the active-projects card counts the projects the table lists", () => {
  const js = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(js, /const activeProjects = this\.projects\.filter\(\(p\) => p\.status === "active"\)\.length/,
    "the card counts every project, not the filtered set");
  assert.match(js, /card\("Active projects", activeProjects, this\.projects\.length - activeProjects \+ " paused"/,
    "the active and paused halves come from the same list");
  assert.doesNotMatch(js, /card\("Active projects", stats\.projects/,
    "no half counts the scoped set beside the total");
});

t("the ribbon icon is the Medha mark, not the old globe", () => {
  const js = fs.readFileSync(path.join(__dirname, "../plugin/main.js"), "utf8");
  const svgLine = js.slice(js.indexOf("const ICON_SVG"), js.indexOf("const ICON_SVG") + 400);
  assert.match(svgLine, /M24 24V78/, "keeps the left stem of the M");
  assert.match(svgLine, /M76 24 50 50/, "keeps the right stroke");
  assert.ok(!/ellipse/.test(svgLine), "the globe arcs are gone");
  const svg = fs.readFileSync(path.join(__dirname, "../assets/medha.svg"), "utf8");
  const geo = (s) => ((s.match(/d="M[^"]+"/g) || []).join("").match(/\d+/g) || []).join(",");
  assert.ok(geo(svg).startsWith(geo(svgLine)), "the logo file uses the same geometry");
});

t("sortTasks orders by priority, by creation and by last activity", () => {
  const mk = (slug, priority, line, started) => ({ slug, priority, line, title: slug, run: { started, ended: "" } });
  const tasks = [mk("old-low", "low", 10, "2026-12-01 09:00"), mk("new-high", "high", 40, ""), mk("mid-high", "high", 20, "2026-12-09 10:00")];
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "priority").map((x) => x.slug), ["mid-high", "new-high", "old-low"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "newest").map((x) => x.slug), ["new-high", "mid-high", "old-low"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "oldest").map((x) => x.slug), ["old-low", "mid-high", "new-high"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "activity").map((x) => x.slug), ["mid-high", "old-low", "new-high"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog").map((x) => x.slug), ["mid-high", "new-high", "old-low"]);
});


class FakeEl {
  constructor(opts = {}) { this.said = [opts.text || ""]; }
  createDiv(opts) { const el = new FakeEl(opts); this.said.push(el); return el; }
  createSpan(opts) { return this.createDiv(opts); }
  createEl(_tag, opts) { return this.createDiv(opts); }
  appendText(text) { this.said.push(text); }
  button(text) { return this.said.filter((x) => x instanceof FakeEl).map((x) => (x.said[0] === text ? x : x.button(text))).find(Boolean); }
  texts() { return this.said.flatMap((x) => (x instanceof FakeEl ? x.texts() : x)).filter(Boolean); }
}

const stamp = (minutes) => {
  const d = new Date(Date.now() - minutes * 60000);
  const p = (x) => String(x).padStart(2, "0");
  return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate()) + " " + p(d.getHours()) + ":" + p(d.getMinutes());
};
const FACTS_NOTE = "## Tasks\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::fresh\n" +
  "  **Title:** Fresh\n  **Run:** started " + stamp(192) + " · harness:hermes\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::dead\n" +
  "  **Title:** Dead\n  **Run:** started " + stamp(26 * 60 + 24) + " · agent codex\n\n" +
  "- [ ] #task owner::agent status::review priority::high type::feature slug::pr\n" +
  "  **Title:** Review\n  **Run:** started 2026-12-10 01:00 · ended 2026-12-10 02:00\n" +
  "  **Trace:** #169 feat/trace-proves-itself · the PR is open · PR #169\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::dateonly\n" +
  "  **Title:** Date only\n  **Run:** started 2026-12-10\n\n" +
  "- [ ] #task owner::agent status::backlog priority::high type::feature slug::plain\n" +
  "  **Title:** Plain\n\n" +
  "- [ ] #task owner::agent status::backlog priority::high type::feature slug::released\n" +
  "  **Title:** Released\n  **Run:** started 2026-12-10 01:00 · agent codex\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::eleven\n" +
  "  **Title:** Eleven\n  **Run:** started " + stamp(11 * 60) + " · agent codex\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::thirteen\n" +
  "  **Title:** Thirteen\n  **Run:** started " + stamp(13 * 60) + " · agent codex\n\n" +
  "- [x] #task owner::agent status::done priority::high type::feature slug::old\n" +
  "  **Title:** Old\n  **Run:** finished 2026-12-01\n" +
  "  **Trace:** the whole block, verbatim, is in [[archived#old]]\n";

let drawTask;

async function clickArchived(present) {
  const opened = [];
  const app = {
    vault: { getAbstractFileByPath: (p) => (present && p === "medha/demo/archived.md" ? { path: p } : null) },
    workspace: { openLinkText: async (...args) => opened.push(args) },
  };
  notices.length = 0;
  await drawTask("old", app).button("Open archived block").onclick({ stopPropagation() {} });
  return { opened, notices: notices.slice() };
}

async function rows() {
  const file = { path: "medha/demo/project.md" };
  const tree = { medha: { path: "medha", children: [{ path: "medha/demo", children: [file] }] }, "medha/demo": { path: "medha/demo", children: [file] } };
  const plugin = Object.create(MedhaPlugin.prototype);
  plugin.settings = { root: "medha" };
  plugin.app = { vault: {
    getAbstractFileByPath: (p) => tree[p] || null,
    cachedRead: async () => FACTS_NOTE,
    adapter: { read: async () => { throw new Error("the board must not read outside the markdown"); } },
  } };
  const [project] = await plugin.loadProjects();
  const view = Object.create(BoardView.prototype);
  view.expanded = new Set();
  const draw = (x, app) => {
    const view = Object.create(BoardView.prototype);
    view.expanded = new Set();
    view.app = app;
    const el = new FakeEl();
    view.taskRow(el, x, true);
    return el;
  };
  drawTask = (slug, app) => draw(project.tasks.find((x) => x.slug === slug), app);
  return Object.fromEntries(project.tasks.map((x) => {
    const el = new FakeEl();
    view.taskRow(el, x, true);
    return [x.slug, el.texts()];
  }));
}

(async () => {
  const extra = /^claimed|^stale$|^#\d/;
  const r = await rows();
  const said = (slug) => r[slug].filter((x) => extra.test(x));
  t("an in-progress Run start shows how long it has been claimed", () => assert.deepStrictEqual(said("fresh"), ["claimed 3.2h"]));
  t("a claim older than twelve hours is stale", () => assert.deepStrictEqual(said("dead"), ["stale", "claimed 26.4h"]));
  t("a run open for 11 hours is not stale and one open for 13 hours is", () => {
    assert.deepStrictEqual(said("eleven"), ["claimed 11.0h"]);
    assert.deepStrictEqual(said("thirteen"), ["stale", "claimed 13.0h"]);
  });
  t("the stale badge sits before the title", () => assert.ok(r.dead.indexOf("stale") < r.dead.indexOf("Dead")));
  t("a Trace that names PR #169 shows #169 and nothing more", () => assert.deepStrictEqual(said("pr"), ["#169"]));
  t("a Run with no parseable start shows no claim", () => assert.deepStrictEqual(said("dateonly"), []));
  t("a backlog task with an open run wears the open-run chip and no claim", () => {
    assert.ok(r.released.includes("open run"));
    assert.ok(!r.released.includes("no run"));
    assert.deepStrictEqual(said("released"), []);
  });
  t("a task with neither a Run nor a PR adds no fact line", () => assert.deepStrictEqual(said("plain"), []));
  const found = await clickArchived(true);
  t("an archived pointer opens the project's archived.md at that heading", () => {
    assert.deepStrictEqual(found.opened, [["medha/demo/archived#old", "medha/demo/project.md", "tab"]]);
    assert.deepStrictEqual(found.notices, []);
  });
  const missing = await clickArchived(false);
  t("a missing archived.md gives a notice and opens nothing", () => {
    assert.deepStrictEqual(missing.opened, []);
    assert.deepStrictEqual(missing.notices, ["Archive not found: medha/demo/archived.md"]);
  });
  t("a task without the pointer has no archived action", () => {
    assert.strictEqual(drawTask("pr", {}).button("Open archived block"), undefined);
  });
  finish("plugin board tests passed");
})().catch((err) => { console.error(err); process.exit(1); });
