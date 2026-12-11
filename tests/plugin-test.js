// Unit tests for the pure parsing/summary functions of the Obsidian plugin.
// Usage: node tests/plugin-test.js
"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const MedhaPlugin = require("../plugin/main.js");
const { BoardView, parseProject, summarize, filterTasks, sortTasks, splitCode, slugify, uniqueSlug, safeText, buildTaskBlock, addTask, removeTask, runCommand, waiting, noteRows, noteTitle, describeError } = require("../plugin/main.js");
const { execFileSync, spawnSync } = require("child_process");
const os = require("os");

const fx = path.join(__dirname, "fixtures");
let n = 0;
const t = (name, fn) => { fn(); n++; console.log("ok   " + name); };
// The community directory reads manifest.json from the repository root, while the
// installer copies the one inside plugin/. They must never disagree.
t("the two manifests are identical", () => {
  const a = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  const b = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "plugin", "manifest.json"), "utf8"));
  assert.deepStrictEqual(a, b);
});

// What the directory enforces before a plugin can be installed from within Obsidian.
t("the manifest is acceptable to the community directory", () => {
  const m = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  assert.match(m.id, /^[a-z0-9-]+$/);
  assert.ok(!m.id.includes("obsidian") && !m.name.toLowerCase().includes("obsidian"));
  assert.match(m.version, /^\d+\.\d+\.\d+$/);
  assert.ok(m.author && m.minAppVersion);
  assert.strictEqual(m.isDesktopOnly, false);
});

// The description is most of what a reader sees in the directory, so it has to say what the
// plugin does. Naming the app it lives in is redundant there, and leaning on "the app" leaves
// the reader to guess which one: 0.4.1 shipped that way and had to be re-cut.
t("the description says what the plugin does, not where it lives", () => {
  const m = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  const d = m.description;
  assert.ok(!/obsidian/i.test(d), "the description must not name the app it lives in");
  assert.ok(!/\bthe app\b/i.test(d), 'the description must not lean on "the app"');
  assert.ok(d.length > 0 && d.length <= 250, "the description must fit the directory's field");
});


// The directory flags any plugin that calls getFiles/getMarkdownFiles as enumerating the
// vault, because it hands the plugin every path in it. The board only walks its own folder.
t("the board never enumerates the whole vault", () => {
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.ok(!/vault\.getMarkdownFiles\s*\(/.test(src), "getMarkdownFiles() returns the whole vault");
  assert.ok(!/vault\.getFiles\s*\(/.test(src), "getFiles() returns the whole vault");
});
// A board that fails to load used to render an empty pane, which is indistinguishable from a
// vault with no projects. The view now catches the throw and paints the message.
t("describeError keeps the message and the line", () => {
  const err = new Error("vault is not a folder");
  err.stack = "Error: vault is not a folder\n    at loadProjects (plugin/main.js:355:11)";
  const text = describeError(err);
  assert.match(text, /vault is not a folder/);
  assert.match(text, /main\.js:355/);
  assert.strictEqual(describeError(null), "unknown error");
});

t("the view catches a failing read and a failing paint", () => {
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(src, /catch \(err\) \{\s*this\.error = describeError/, "refresh must catch");
  assert.match(src, /this\.paint\(el\);/, "render delegates to paint");
  assert.match(src, /could not be read/, "the banner says what happened");
  assert.match(src, /one unreadable note must not hide the other projects/i, "loadProjects skips a broken file");
});

// Obsidian's vault.read() takes a TFile; handed a string it dereferences file.path and
// throws "reading 'startsWith'", which emptied the board. Keep the loader on TFiles.
t("the loader hands the reader a TFile, not a path", () => {
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(src, /out\.push\(child\);/, "walk must collect the file object");
  assert.match(src, /vault\.cachedRead\(file\)/, "read through cachedRead with a TFile");
  assert.ok(!/vault\.read\(filePath\)/.test(src), "a path string is not a TFile");
});

const demo = fs.readFileSync(path.join(fx, "plugin/project.md"), "utf8");
const atlas = parseProject(demo, "atlas", "medha/atlas/project.md");

t("frontmatter and description", () => {
  assert.strictEqual(atlas.name, "Atlas Notes");
  assert.strictEqual(atlas.status, "active");
  assert.match(atlas.description, /Synthetic project/);
});

t("task fields, title and run", () => {
  const s = atlas.tasks.find((x) => x.slug === "sync-engine-rewrite");
  assert.strictEqual(s.status, "review");
  assert.strictEqual(s.owner, "agent");
  assert.strictEqual(s.priority, "high");
  assert.strictEqual(s.title, "Rewrite the sync engine around an append-only change log");
  assert.strictEqual(s.run.branch, "feat/change-log");
  assert.strictEqual(s.run.started, "2026-10-10 08:10");
  assert.strictEqual(s.run.ended, "2026-10-10 11:45");
  assert.deepStrictEqual(s.trace.commits, ["abc1234", "def5678"]);
});

t("continuation lines extend the previous field", () => {
  const s = atlas.tasks.find((x) => x.slug === "sync-engine-rewrite");
  assert.match(s.description, /change log\.\s+Keep the old protocol/);
});

t("task line numbers point at the checkbox line", () => {
  const lines = demo.split("\n");
  for (const x of atlas.tasks) assert.match(lines[x.line], /^- \[[ x]\] #task /);
});

t("every task line of the fixture is parsed", () => {
  const count = demo.split("\n").filter((l) => /^- \[[ x]\] #task /.test(l)).length;
  assert.strictEqual(atlas.tasks.length, count);
});

t("title falls back to the slug", () => {
  const p = parseProject("# X\n\n- [ ] #task owner::me status::backlog priority::low type::chore slug::no-title\n", "x", "x");
  assert.strictEqual(p.tasks[0].title, "no-title");
});

t("summarize counts by status and flags", () => {
  const s = summarize([atlas]);
  const total = Object.values(s.byStatus).reduce((a, b) => a + b, 0);
  assert.strictEqual(total, atlas.tasks.length);
  assert.strictEqual(s.projects, 1);
  assert.strictEqual(s.open, atlas.tasks.filter((x) => x.status !== "done").length);
});

t("filterTasks by owner, project and query", () => {
  const all = atlas.tasks;
  assert.ok(filterTasks(all, { owner: "agent", project: "all", query: "" }).every((x) => x.owner === "agent"));
  assert.strictEqual(filterTasks(all, { owner: "all", project: "other", query: "" }).length, 0);
  const q = filterTasks(all, { owner: "all", project: "all", query: "SYNC ENGINE" });
  assert.ok(q.length >= 1 && q.every((x) => /sync engine/i.test(x.title + x.slug)));
});

t("splitCode separates inline code from plain text", () => {
  assert.deepStrictEqual(splitCode("run `<branch-name>` now"), [
    { text: "run " }, { text: "<branch-name>", code: true }, { text: " now" },
  ]);
  assert.deepStrictEqual(splitCode("no code here"), [{ text: "no code here" }]);
  assert.deepStrictEqual(splitCode("`a` and `b`").filter((x) => x.code).map((x) => x.text), ["a", "b"]);
});

t("splitCode leaves an unmatched backtick as plain text", () => {
  assert.deepStrictEqual(splitCode("odd ` tick"), [{ text: "odd ` tick" }]);
  assert.deepStrictEqual(splitCode(""), []);
});

// ---- adding a personal task

t("slugify makes a short kebab-case slug", () => {
  assert.strictEqual(slugify("Fix the Café login!"), "fix-the-cafe-login");
  assert.strictEqual(slugify("one two three four five six seven"), "one-two-three-four-five");
  assert.strictEqual(slugify("¿¡!?"), "task");
});

t("uniqueSlug appends -2, -3 on collision", () => {
  assert.strictEqual(uniqueSlug("a-b", new Set()), "a-b");
  assert.strictEqual(uniqueSlug("a-b", new Set(["a-b"])), "a-b-2");
  assert.strictEqual(uniqueSlug("a-b", new Set(["a-b", "a-b-2"])), "a-b-3");
});

t("safeText wraps tag-like text and leaves the rest alone", () => {
  assert.strictEqual(safeText("use <branch-name> here"), "use `<branch-name>` here");
  assert.strictEqual(safeText("close </div> now"), "close `</div>` now");
  assert.strictEqual(safeText("already `<x>` ok"), "already `<x>` ok");
  assert.strictEqual(safeText("a < b and x <3"), "a < b and x <3");
  assert.strictEqual(safeText("see <https://example.com>"), "see <https://example.com>");
});

t("buildTaskBlock writes the exact protocol lines for a personal task", () => {
  const b = buildTaskBlock({ title: "Call the bank", description: "About the card", priority: "high", type: "chore", slug: "call-the-bank" });
  assert.strictEqual(
    b,
    "- [ ] #task owner::me status::backlog priority::high type::chore slug::call-the-bank\n" +
      "  **Title:** Call the bank\n  **Description:** About the card"
  );
});

t("buildTaskBlock sanitizes: one line, 80 chars, valid enums, safe text", () => {
  const b = buildTaskBlock({ title: "x".repeat(100) + "\nsecond", description: "", priority: "urgent", type: "weird", slug: "x" });
  const [head, title] = b.split("\n");
  assert.match(head, /priority::medium type::chore /);
  assert.strictEqual(title, "  **Title:** " + "x".repeat(80));
  assert.ok(!/Description/.test(b), "empty description is omitted");
  assert.match(buildTaskBlock({ title: "Fix <name>", slug: "f" }), /\*\*Title:\*\* Fix `<name>`/);
});

const base = fs.readFileSync(path.join(fx, "plugin/project.md"), "utf8");

t("addTask appends at the end of ## Tasks and round-trips through parseProject", () => {
  const before = parseProject(base, "atlas", "p");
  const r = addTask(base, { title: "Renew passport", description: "Before March", priority: "high", type: "chore" });
  assert.strictEqual(r.slug, "renew-passport");
  assert.ok(r.text.startsWith(base.replace(/\s+$/, "")), "existing text is untouched");
  const after = parseProject(r.text, "atlas", "p");
  assert.strictEqual(after.tasks.length, before.tasks.length + 1);
  const n = after.tasks[after.tasks.length - 1];
  assert.deepStrictEqual([n.owner, n.status, n.priority, n.type, n.title, n.description, n.checked],
    ["me", "backlog", "high", "chore", "Renew passport", "Before March", false]);
});

t("addTask avoids slug collisions and inserts before a following section", () => {
  const text = "---\nproject: p\n---\n# P\n\n## Tasks\n\n- [ ] #task owner::me status::backlog priority::low type::chore slug::buy-milk\n  **Title:** Buy milk\n\n## Notes\n\nhello\n";
  const r = addTask(text, { title: "Buy milk" });
  assert.strictEqual(r.slug, "buy-milk-2");
  assert.ok(r.text.indexOf("slug::buy-milk-2") < r.text.indexOf("## Notes"));
  assert.ok(r.text.endsWith("## Notes\n\nhello\n"));
});

t("addTask creates the ## Tasks section when it is missing", () => {
  const r = addTask("---\nproject: p\n---\n# P\n", { title: "First thing" });
  assert.match(r.text, /\n## Tasks\n\n- \[ \] #task owner::me /);
  assert.strictEqual(parseProject(r.text, "p", "p").tasks.length, 1);
});

t("addTask rejects an empty title", () => {
  assert.throws(() => addTask(base, { title: "   " }), /title/i);
});

// ---- running and deleting tasks from the board

t("runCommand gives a copyable skill command for backlog, in-progress and review tasks", () => {
  const bySlug = (s) => atlas.tasks.find((x) => x.slug === s);
  assert.strictEqual(runCommand(bySlug("reminders")), "/medha-run task:reminders project:atlas");
  assert.strictEqual(runCommand(bySlug("dark-mode-polish")), "/medha-run task:dark-mode-polish project:atlas");
  assert.strictEqual(runCommand(bySlug("sync-engine-rewrite")), "/medha-done sync-engine-rewrite project:atlas", "a review task is closed with the slug, not the run prefix");
  assert.strictEqual(runCommand(bySlug("attachment-quota")), "", "a blocked task has nothing to launch");
  assert.strictEqual(runCommand(bySlug("rename-assets")), "", "a done task has nothing to launch");
});

t("runCommand leaves the parsed project untouched", () => {
  const before = parseProject(demo, "atlas", "medha/atlas/project.md");
  const snapshot = JSON.stringify(before.tasks.map((x) => [x.slug, x.status, x.owner]));
  for (const x of before.tasks) runCommand(x);
  const after = parseProject(demo, "atlas", "medha/atlas/project.md");
  assert.strictEqual(after.tasks.length, before.tasks.length);
  assert.strictEqual(JSON.stringify(after.tasks.map((x) => [x.slug, x.status, x.owner])), snapshot);
});

t("removeTask refuses a task owned by the agent", () => {
  assert.throws(() => removeTask(demo, "reminders"), /Only your own tasks can be deleted/);
  assert.throws(() => removeTask(demo, "conflict-ui"), /Only your own tasks can be deleted/);
});

t("removeTask refuses a task that is in progress", () => {
  assert.throws(() => removeTask(demo, "dark-mode-polish"), /A task in progress cannot be deleted/);
});

t("removeTask removes one of your own tasks and keeps the rest intact", () => {
  const before = parseProject(demo, "atlas", "medha/atlas/project.md");
  const text = removeTask(demo, "ios-share-sheet");
  assert.ok(!/slug::ios-share-sheet/.test(text), "the task line is gone");
  assert.ok(!/design files have not been delivered/.test(text), "its blocks are gone");
  const after = parseProject(text, "atlas", "medha/atlas/project.md");
  assert.strictEqual(after.tasks.length, before.tasks.length - 1);
  assert.ok(after.tasks.some((x) => x.slug === "dark-mode-polish"), "other personal tasks stay");
});

t("removeTask rejects an unknown slug", () => {
  assert.throws(() => removeTask(demo, "no-such-task"), /Task not found/);
});

t("the written note passes medha lint", () => {
  const medha = process.env.MEDHA_BIN || path.join(__dirname, "../target/release/medha");
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "medha-plugin-"));
  fs.mkdirSync(path.join(tmp, "notes"));
  const f = path.join(tmp, "project.md");
  const doc = "---\ntitle: P\nproject: p\nstatus: active\nrepo: /x\ntags:\n  - project\n---\n# P\n\n> one line\n\n---\n\n## Tasks\n";
  const r = addTask(addTask(doc, { title: "First thing", priority: "low" }).text, { title: "Use <branch-name> now", description: "With <x>" });
  fs.writeFileSync(f, r.text);
  const out = spawnSync(medha, ["lint", f], { encoding: "utf8" });
  assert.strictEqual(out.status, 0, out.stdout + out.stderr);
  assert.strictEqual((out.stdout + out.stderr).trim(), "");
  fs.rmSync(tmp, { recursive: true });
});

// ---- a project's notes (protocol section 9)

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

// A status token that lags behind the Run block used to hide the task from every card and tab.
t("an open run shows as in progress even when the token says backlog", () => {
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
  assert.strictEqual(by.lagging, "in-progress");
  assert.strictEqual(by.closed, "done");
  assert.strictEqual(by.unknown, "backlog", "a token outside STATUSES falls back instead of vanishing");
  assert.strictEqual(summarize([p]).byStatus["in-progress"], 1);
});

// Review is the owner's queue, so the age of a review task has to read as time spent waiting.
t("a review task says how long it has waited", () => {
  const now = new Date(2026, 11, 10, 12, 0);
  assert.strictEqual(waiting("2026-12-07 12:00", now), "waiting 3d");
  assert.strictEqual(waiting("2026-12-10 10:00", now), "waiting 2h");
  assert.strictEqual(waiting("", now), "");
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.match(src, /t\.status === "review" \? waiting\(/, "the Review tab row shows the wait");
  assert.match(src, /r\.createSpan\(\{ cls: "medha-when", text: waiting\(/, "the review card shows the wait");
});

// "1 in progress" hides who is working; the stat card and the chip both have to name the agent.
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

// The card read "1 active, 4 paused" beside a table of five active rows: it counted the
// selected project on one half and every project on the other.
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

// The board has to be orderable: the line number is the creation order the vault keeps.
t("sortTasks orders by priority, by creation and by last activity", () => {
  const mk = (slug, priority, line, started) => ({ slug, priority, line, title: slug, run: { started, ended: "" } });
  const tasks = [mk("old-low", "low", 10, "2026-12-01 09:00"), mk("new-high", "high", 40, ""), mk("mid-high", "high", 20, "2026-12-09 10:00")];
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "priority").map((x) => x.slug), ["mid-high", "new-high", "old-low"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "newest").map((x) => x.slug), ["new-high", "mid-high", "old-low"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "oldest").map((x) => x.slug), ["old-low", "mid-high", "new-high"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog", "activity").map((x) => x.slug), ["mid-high", "old-low", "new-high"]);
  assert.deepStrictEqual(sortTasks(tasks, "backlog").map((x) => x.slug), ["mid-high", "new-high", "old-low"]);
});

// ---- the facts medha status --check caches: what a row says, through loadProjects and taskRow

class FakeEl {
  constructor(opts = {}) { this.said = [opts.text || ""]; }
  createDiv(opts) { const el = new FakeEl(opts); this.said.push(el); return el; }
  createSpan(opts) { return this.createDiv(opts); }
  createEl(_tag, opts) { return this.createDiv(opts); }
  appendText(text) { this.said.push(text); }
  texts() { return this.said.flatMap((x) => (x instanceof FakeEl ? x.texts() : x)).filter(Boolean); }
}

const FACTS_NOTE = "## Tasks\n\n" +
  "- [ ] #task owner::agent status::in-progress priority::high type::feature slug::dead\n" +
  "  **Title:** Dead\n  **Run:** started 2026-12-10 01:46 · agent codex\n\n" +
  "- [ ] #task owner::agent status::review priority::high type::feature slug::pr\n" +
  "  **Title:** Review\n  **Run:** started 2026-12-10 01:00 · ended 2026-12-10 02:00\n  **Trace:** PR #147\n";
const checked = new Date(Date.now() - 3 * 60000);
const factsCache = (pr, reason) => JSON.stringify({ generated: checked.toISOString(), projects: { demo: { tasks: {
  dead: { claim_hours: 26.4, stale: true, pr: null },
  pr: { claim_hours: null, stale: false, pr, ...(reason ? { reason } : {}) },
} } } });

// The texts of each row, for a vault whose cache holds `cache` (null: no file).
async function rows(cache, mtime) {
  const file = { path: "medha/demo/project.md", stat: { mtime } };
  const tree = { medha: { path: "medha", children: [{ path: "medha/demo", children: [file] }] }, "medha/demo": { path: "medha/demo", children: [file] } };
  const plugin = Object.create(MedhaPlugin.prototype);
  plugin.settings = { root: "medha" };
  plugin.app = { vault: {
    getAbstractFileByPath: (p) => tree[p] || null,
    cachedRead: async () => FACTS_NOTE,
    adapter: { read: async (p) => { if (cache === null || p !== "medha/.board.json") throw new Error("ENOENT"); return cache; } },
  } };
  const [project] = await plugin.loadProjects();
  const view = Object.create(BoardView.prototype);
  view.expanded = new Set();
  return Object.fromEntries(project.tasks.map((x) => {
    const el = new FakeEl();
    view.taskRow(el, x, true);
    return [x.slug, el.texts()];
  }));
}

(async () => {
  const draft = { number: 147, state: "OPEN", draft: true, failing: 1 };
  const before = checked.getTime() - 1000;
  const extra = /^claimed|^stale$|^#\d/;
  const none = (r) => Object.values(r).flat().filter((x) => extra.test(x));

  const r = await rows(factsCache(draft), before);
  t("a stale claim shows its badge and its age", () => assert.deepStrictEqual(r.dead.filter((x) => extra.test(x)), ["stale", "claimed 26h"]));
  t("a review row shows its PR in one line", () => assert.deepStrictEqual(r.pr.filter((x) => extra.test(x)), ["#147 draft · 1 failing check · checked 3m ago"]));
  t("the stale badge sits before the title", () => assert.ok(r.dead.indexOf("stale") < r.dead.indexOf("Dead")));

  const merged = await rows(factsCache({ number: 147, state: "MERGED", draft: false, failing: 0 }), before);
  t("a merged PR says merged", () => assert.ok(merged.pr.includes("#147 merged · checked 3m ago")));

  const quiet = await rows(factsCache(null, "no PR in trace"), before);
  t("a review row without a PR says why", () => assert.deepStrictEqual(quiet.pr.filter((x) => x === "no PR in trace"), ["no PR in trace"]));
  const both = await rows(factsCache(draft, "no PR in trace"), before);
  t("a PR line wins over the reason", () => assert.deepStrictEqual(both.pr.filter((x) => extra.test(x) || x === "no PR in trace"), ["#147 draft · 1 failing check · checked 3m ago"]));

  const absent = [["no cache", null, before], ["a cache older than the ledger", factsCache(draft), checked.getTime() + 1000],
    ["a ledger of unknown age", factsCache(draft), undefined], ["a truncated cache", "{\"generated\":", before], ["a cache that is not one", "null", before]];
  for (const [name, cache, mtime] of absent) {
    const got = none(await rows(cache, mtime));
    t(name + " adds no text", () => assert.deepStrictEqual(got, []));
  }
  console.log("plugin tests passed (" + n + ")");
})().catch((err) => { console.error(err); process.exit(1); });
