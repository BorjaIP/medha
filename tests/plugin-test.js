// Unit tests for the pure parsing/summary functions of the Obsidian plugin.
// Usage: node tests/plugin-test.js
"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const MedhaPlugin = require("../plugin/main.js");
const { parseProject, summarize, filterTasks, sortTasks, ago, splitCode, slugify, uniqueSlug, safeText, buildTaskBlock, addTask, removeTask, runCommand, noteRows, noteTitle, describeError } = MedhaPlugin;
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

t("runCommand gives a copyable skill command for backlog and in-progress tasks", () => {
  const bySlug = (s) => atlas.tasks.find((x) => x.slug === s);
  assert.strictEqual(runCommand(bySlug("reminders")), "/medha-run task:reminders project:atlas");
  assert.strictEqual(runCommand(bySlug("dark-mode-polish")), "/medha-run task:dark-mode-polish project:atlas");
  assert.strictEqual(runCommand(bySlug("sync-engine-rewrite")), "", "a review task has nothing to launch");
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

t("the written note passes medha-lint.sh", () => {
  // MEDHA_IMPL=rust points MEDHA_SCRIPTS at tests/shims, so the same test lints with the binary.
  const lint = path.join(process.env.MEDHA_SCRIPTS || path.join(__dirname, "../scripts"), "medha-lint.sh");
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "medha-plugin-"));
  fs.mkdirSync(path.join(tmp, "notes"));
  const f = path.join(tmp, "project.md");
  const doc = "---\ntitle: P\nproject: p\nstatus: active\nrepo: /x\ntags:\n  - project\n---\n# P\n\n> one line\n\n---\n\n## Tasks\n";
  const r = addTask(addTask(doc, { title: "First thing", priority: "low" }).text, { title: "Use <branch-name> now", description: "With <x>" });
  fs.writeFileSync(f, r.text);
  const out = spawnSync("bash", [lint, f], { encoding: "utf8" });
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

// ======================================================================================
// Obsidian parity (INV-01..INV-19 of the compatibility contract).
//
// The plugin reads the ledger on its own, in JavaScript, and the Rust `medha` binary writes
// it. Everything below pins what the plugin does TODAY with the inputs the binary produces
// or a person edits, so a format drift fails here instead of in somebody's vault.
// tests/obsidian-parity.js drives the compiled binary; this part needs no binary.
//
// Where a test pins a plugin quirk (marked "deferred"), it documents the behaviour so that a
// future fix(plugin) PR changes the assertion on purpose and not by accident.
// ======================================================================================

const pfx = path.join(fx, "plugin");
const readFx = (name) => fs.readFileSync(path.join(pfx, name), "utf8");
const bareLF = (s) => /(?<!\r)\n/.test(s);
const taskLine = (extra) => "- [ ] #task owner::agent status::backlog priority::medium type::chore slug::" + extra;
const tasksDoc = (body) => "---\ntitle: T\nproject: t\nstatus: active\n---\n# T\n\n## Tasks\n\n" + body + "\n";
const only = (text) => parseProject(text, "t", "medha/t/project.md").tasks;
const traceOf = (trace) => only(tasksDoc(taskLine("x") + "\n  **Trace:** " + trace))[0].trace;

// An in-memory vault with Obsidian's contract: folders have `children`, files carry `stat`,
// cachedRead() takes a TFile and rejects a path string. Returns the plugin's own loadProjects.
function makeVault(files) {
  const index = new Map();
  const reads = [];
  const dir = (p) => {
    if (!index.has(p)) {
      index.set(p, { path: p, children: [] });
      const cut = p.lastIndexOf("/");
      if (cut > 0) dir(p.slice(0, cut)).children.push(index.get(p));
    }
    return index.get(p);
  };
  for (const [p, v] of Object.entries(files)) {
    const node = { path: p, text: typeof v === "string" ? v : v.text, stat: { mtime: typeof v === "string" ? 0 : v.mtime || 0 } };
    index.set(p, node);
    dir(p.slice(0, p.lastIndexOf("/"))).children.push(node);
  }
  const inst = Object.create(MedhaPlugin.prototype);
  inst.settings = { root: "medha" };
  inst.app = {
    vault: {
      getAbstractFileByPath: (p) => index.get(p) || null,
      cachedRead: async (f) => {
        if (!f || typeof f === "string") throw new Error("cachedRead needs a TFile");
        reads.push(f.path);
        return f.text;
      },
      read: async () => { throw new Error("vault.read() must not be needed"); },
    },
  };
  return { reads, load: () => MedhaPlugin.prototype.loadProjects.call(inst) };
}

function diskFiles(abs, rel, out = {}) {
  for (const e of fs.readdirSync(abs, { withFileTypes: true })) {
    const a = path.join(abs, e.name);
    const r = rel + "/" + e.name;
    if (e.isDirectory()) diskFiles(a, r, out);
    else if (e.name.endsWith(".md")) out[r] = { text: fs.readFileSync(a, "utf8"), mtime: fs.statSync(a).mtimeMs };
  }
  return out;
}

// The tests that need an `await` queue up here and run at the end, so the summary line below
// is printed once, last, and counts every test that ran.
const queued = [];
const ta = (name, fn) => queued.push([name, fn]);

// What the board draws, taken from the same pure functions it calls (plugin/main.js 492-494,
// 619, 709-711, 674-680). The source-pin test below fails if the render code stops saying this.
const pct = (p) => (p.tasks.length ? Math.round((100 * p.tasks.filter((x) => x.status === "done").length) / p.tasks.length) : 0);
const open = (p) => p.tasks.filter((x) => x.status !== "done").length;
const tab = (projects, status, f) =>
  sortTasks(filterTasks(projects.flatMap((p) => p.tasks), Object.assign({ owner: "all", project: "all", query: "" }, f)).filter((x) => x.status === status), status);
const facts = (x) => {
  const out = [];
  if (x.run.branch) out.push("branch " + x.run.branch);
  if (x.run.started) out.push("started " + x.run.started);
  if (x.run.ended) out.push("ended " + x.run.ended);
  if (x.trace.commits.length) out.push(x.trace.commits.length + " commits");
  if (x.trace.pr) out.push("PR #" + x.trace.pr);
  return out.join(" · ");
};

t("the board's progress, facts and tab code still says what these tests mirror", () => {
  const src = fs.readFileSync(path.join(__dirname, "../plugin/main.js"), "utf8");
  assert.ok(src.includes("Math.round((100 * done) / p.tasks.length)"), "progress is done / all tasks");
  assert.ok(src.includes('facts.push(t.trace.commits.length + " commits")'), "facts say N commits, even for one");
  assert.ok(src.includes('facts.push("PR #" + t.trace.pr)'), "facts show the PR number");
  assert.ok(src.includes("sortTasks(tasks.filter((t) => t.status === s.tab), s.tab)"), "a tab is the status filter, sorted");
  assert.ok(!/engram/.test(src), "the plugin neither parses nor renders an engram key");
});

// ---- INV-01 board path shape · INV-03 reserved folders · INV-04 notes naming
ta("INV-01/03/04: only medha/<slug>/project.md is a project, reserved folders and odd names never are", async () => {
  const v = makeVault({
    "medha/atlas/project.md": tasksDoc(taskLine("one")),
    "medha/atlas/nested/project.md": tasksDoc(taskLine("deep")),
    "medha/atlas/board.md": tasksDoc(taskLine("wrong-name")),
    "medha/upper/PROJECT.md": tasksDoc(taskLine("wrong-case")),
    "medha/atlas/loop.md": "# loop\n",
    "medha/atlas/verify.md": "# verify\n",
    "medha/atlas/logs/2026-12.md": "# Log 2026-12\n\n- 2026-12-09 09:00 · done · one\n",
    "medha/sessions/hermes/2026-12-09.md": "# session\n",
    "medha/journal/2026-12-09.md": "# journal\n",
    "medha/inbox/capture.md": "# capture\n",
    "medha/templates/Project.md": "# template\n",
    "medha/atlas/notes/architecture.md": { text: "# a\n", mtime: 1000 },
    "medha/atlas/notes/UPPER.MD": { text: "# upper\n", mtime: 9000 },
    "medha/atlas/notes/lessons.md": { text: "# l\n", mtime: 2000 },
  });
  const projects = await v.load();
  assert.deepStrictEqual(projects.map((p) => p.slug), ["atlas"]);
  assert.deepStrictEqual(v.reads, ["medha/atlas/project.md"], "nothing else is ever opened");
  assert.deepStrictEqual(projects[0].notes.map((r) => r.title), ["Lessons", "Architecture"], "UPPER.MD is skipped, newest first");
});

ta("INV-01: a vault with no medha/ folder is an empty board, not an error", async () => {
  assert.deepStrictEqual(await makeVault({ "elsewhere/x.md": "# x\n" }).load(), []);
});

// ---- INV-02 folder slug == frontmatter project:
t("INV-02: the slug of a project is its folder, not its project: key", () => {
  const p = parseProject("---\ntitle: Demo\nproject: other-slug\nstatus: active\n---\n# Demo\n", "folder-slug", "medha/folder-slug/project.md");
  assert.strictEqual(p.slug, "folder-slug", "the plugin ignores project:, so the binary must keep them equal");
  assert.strictEqual(p.name, "Demo");
});

t("INV-04: noteRows sorts by mtime, newest first, and flat before nested on a tie", () => {
  const rows = noteRows([
    { path: NOTES + "/architecture.md", stat: { mtime: 1000 } },
    { path: NOTES + "/adr/change-log.md", stat: { mtime: 1500 } },
    { path: NOTES + "/lessons.md", stat: { mtime: 2000 } },
  ], NOTES);
  assert.deepStrictEqual(rows.map((r) => r.title), ["Lessons", "Change log", "Architecture"]);
  const tie = noteRows([
    { path: NOTES + "/adr/change-log.md", stat: { mtime: 1000 } },
    { path: NOTES + "/glossary.md", stat: { mtime: 1000 } },
  ], NOTES);
  assert.deepStrictEqual(tie.map((r) => r.title), ["Glossary", "Change log"]);
  assert.strictEqual(tie[0].mtime, 1000);
});

t("INV-04: noteRows alone would accept .MD, so the case rule lives in walk()", () => {
  assert.deepStrictEqual(noteRows([NOTES + "/UPPER.MD"], NOTES).map((r) => r.title), ["UPPER"]);
  const src = fs.readFileSync(path.join(__dirname, "../plugin/main.js"), "utf8");
  assert.ok(src.includes('child.path.endsWith(".md")'), "walk() is the case-sensitive gate");
});

// ---- INV-05 BOM / fences / CRLF
t("INV-05: a UTF-8 BOM hides the frontmatter but not the tasks (deferred plugin bug)", () => {
  const buf = fs.readFileSync(path.join(pfx, "bom.md"));
  assert.deepStrictEqual([...buf.slice(0, 3)], [0xef, 0xbb, 0xbf]);
  const p = parseProject(buf.toString("utf8"), "bom-proj", "medha/bom-proj/project.md");
  // Deferred: plugin/main.js:30 compares lines[0] with "---", and the BOM makes it "\uFEFF---".
  // title, status and repo fall back to the defaults. A future fix(plugin) PR flips these three.
  assert.strictEqual(p.name, "bom-proj");
  assert.strictEqual(p.status, "active");
  assert.strictEqual(p.repo, "");
  assert.strictEqual(p.description, "Project saved with a UTF-8 BOM.");
  assert.strictEqual(p.tasks.length, 2);
  const lines = buf.toString("utf8").split("\n");
  for (const x of p.tasks) assert.match(lines[x.line], /^- \[[ x]\] #task /);
  assert.strictEqual(runCommand(p.tasks[0]), "/medha-run task:bom-backlog project:bom-proj");
  assert.strictEqual(facts(p.tasks[1]), "started 2026-11-01 09:00 · ended 2026-11-01 10:00 · 1 commits");
  assert.strictEqual(pct(p), 50);
  assert.strictEqual(open(p), 1);
});

t("INV-05: a CRLF note parses without a trailing \\r and the writers keep CRLF", () => {
  const raw = readFx("crlf.md");
  assert.ok(raw.includes("\r\n") && !bareLF(raw), "the fixture is CRLF on every line");
  const p = parseProject(raw, "crlf-proj", "medha/crlf-proj/project.md");
  assert.deepStrictEqual([p.name, p.status, p.repo, p.description], ["Windows Vault", "active", "C:\\work\\windows-vault", "Synced from Windows with CRLF line endings."]);
  assert.deepStrictEqual(p.tasks.map((x) => x.slug), ["crlf-agent", "crlf-personal"]);
  for (const x of p.tasks) for (const k of ["title", "description", "slug", "status"]) assert.ok(!/\r/.test(x[k]), k + " has a \\r");
  assert.deepStrictEqual(p.tasks[0].run, { started: "2026-11-05 08:30", branch: "fix/crlf" });
  assert.strictEqual(pct(p), 0);
  assert.strictEqual(open(p), 2);
  assert.strictEqual(facts(p.tasks[0]), "branch fix/crlf · started 2026-11-05 08:30");
  assert.strictEqual(runCommand(p.tasks[1]), "/medha-run task:crlf-personal project:crlf-proj");
  const added = addTask(raw, { title: "Third CRLF item", priority: "medium", type: "chore" }).text;
  assert.ok(added.includes("\r\n") && !bareLF(added), "addTask keeps CRLF");
  assert.strictEqual(only(added).length, 3);
  const removed = removeTask(raw, "crlf-personal");
  assert.ok(removed.includes("\r\n") && !bareLF(removed), "removeTask keeps CRLF");
  assert.deepStrictEqual(only(removed).map((x) => x.slug), ["crlf-agent"]);
});

t("INV-05: the CRLF board shows one personal task with a Delete button and one agent task without", () => {
  const p = parseProject(readFx("crlf.md"), "crlf-proj", "medha/crlf-proj/project.md");
  assert.deepStrictEqual(tab([p], "in-progress").map((x) => x.slug), ["crlf-agent"]);
  assert.strictEqual(ago(p.tasks[0].run.started, new Date(2026, 10, 5, 10, 30)), "2h ago", "the When column of the running task");
  const deletable = (x) => x.owner === "me" && x.status !== "in-progress";
  assert.deepStrictEqual(p.tasks.filter(deletable).map((x) => x.slug), ["crlf-personal"]);
  const s = summarize([p]);
  assert.deepStrictEqual([s.projects, s.open, s.byStatus["in-progress"], s.byStatus.review, s.byStatus.blocked], [1, 2, 1, 0, 0]);
});

// ---- INV-06 unquoted, #-free scalars
t("INV-06: unknown frontmatter keys are ignored and do not hide tasks", () => {
  const p = parseProject(readFx("unknown-frontmatter.md"), "unknown-fm", "medha/unknown-fm/project.md");
  assert.strictEqual(p.name, "Unknown Keys");
  assert.strictEqual(p.status, "active");
  assert.strictEqual(p.repo, "/demo/unknown");
  assert.strictEqual(p.description, "Project with extra frontmatter keys.");
  assert.strictEqual(p.tasks.length, 1);
  assert.deepStrictEqual([p.tasks[0].slug, p.tasks[0].title], ["fm-task", "Ignore extra frontmatter keys"]);
  for (const k of ["review_wip_cap", "custom_owner", "team_tier", "watchers"]) assert.ok(!(k in p), k + " leaked onto the project");
  assert.match(readFx("unknown-frontmatter.md").split("\n")[p.tasks[0].line], /^- \[ \] #task /);
  assert.strictEqual(runCommand(p.tasks[0]), "/medha-run task:fm-task project:unknown-fm");
  assert.strictEqual(sortTasks(tab([p], "backlog"), "backlog").length, 1);
});

t("INV-06: quotes are kept and # cuts a value, which is why the binary writes plain scalars", () => {
  const title = (line) => parseProject("---\n" + line + "\n---\n# x\n", "s", "p").name;
  assert.strictEqual(title('title: "Atlas"'), '"Atlas"', "quotes are not stripped");
  assert.strictEqual(title("title: C# Notes"), "C", "# starts a comment even inside a value");
  assert.strictEqual(title("title: Atlas Notes   # a comment"), "Atlas Notes");
});

// ---- INV-07 canonical ## Tasks
t("INV-07: a #task line inside a code fence is still a task, and ### Tasks is not ## Tasks", () => {
  const fenced = "# P\n\n## Notes\n\n```\n" + taskLine("fenced") + "\n```\n";
  assert.deepStrictEqual(only(fenced).map((x) => x.slug), ["fenced"], "fences are not understood: keep prose free of task lines");
  const h3 = "---\nproject: p\n---\n# P\n\n### Tasks\n\n" + taskLine("old") + "\n";
  const r = addTask(h3, { title: "New one" });
  assert.strictEqual((r.text.match(/^## Tasks\s*$/gm) || []).length, 1, "a canonical ## Tasks is created");
  assert.ok(r.text.includes("### Tasks"), "the odd heading is left alone");
  assert.strictEqual(only(r.text).length, 2);
});

// ---- INV-08 task header syntax
t("INV-08: only [ ], [x] and [X] open a task; [-] and [~] are invisible", () => {
  const body = ["-", "~", "X"].map((m, i) => "- [" + m + "] #task owner::agent status::" + (m === "X" ? "done" : "backlog") + " priority::low type::chore slug::" + ["dash", "tilde", "upper"][i]).join("\n");
  const tasks = only(tasksDoc(body));
  assert.deepStrictEqual(tasks.map((x) => [x.slug, x.checked]), [["upper", true]]);
});

t("INV-08: key::value needs no space after the colons and stops at whitespace", () => {
  const x = only(tasksDoc("- [ ] #task owner::me status::backlog priority::low type::chore slug::a-b"))[0];
  assert.deepStrictEqual([x.owner, x.slug], ["me", "a-b"]);
  const loose = only(tasksDoc("- [ ] #task owner:: me status::backlog slug::c"))[0];
  assert.strictEqual(loose.owner, "agent", "a space after :: loses the value (the default applies)");
});

// ---- INV-09 closed enums
t("INV-09: a task outside the enums counts as open but is on no tab and no owner filter", () => {
  const p = parseProject(tasksDoc("- [ ] #task owner::bot status::ready priority::medium type::chore slug::hidden-task"), "t", "medha/t/project.md");
  assert.strictEqual(summarize([p]).open, 1);
  const inTabs = ["review", "in-progress", "backlog", "blocked", "done"].reduce((m, st) => m + tab([p], st).length, 0);
  assert.strictEqual(inTabs, 0, "no tab shows it");
  assert.deepStrictEqual(filterTasks(p.tasks, { owner: "agent", project: "all", query: "" }), []);
  assert.deepStrictEqual(filterTasks(p.tasks, { owner: "me", project: "all", query: "" }), []);
});

// ---- INV-10 extension tokens · INV-12 blocks · INV-14 Run
t("INV-10/12/14: extension tokens and the newer blocks leave title, description, run and note intact", () => {
  const raw = readFx("rejected-list.md");
  const p = parseProject(raw, "rej-proj", "medha/rej-proj/project.md");
  const x = p.tasks.find((y) => y.slug === "retry-after-reject");
  assert.deepStrictEqual([x.blocked_by, x.milestone, x.touch, x.budget], ["prep-step", "v1", "src/cli.rs", "80k,25m,3a,120c"]);
  assert.deepStrictEqual([x.project, x.path, x.checked], ["rej-proj", "medha/rej-proj/project.md", false]);
  assert.match(raw.split("\n")[x.line], /^- \[ \] #task /);
  assert.ok(!("fields" in x), "the scratch fields are gone");
  assert.strictEqual(x.title, "Retry after two rejections");
  assert.strictEqual(x.description, "Handle the null payload case cleanly.");
  assert.strictEqual(x.acceptance, "Regression test covers empty input.");
  assert.strictEqual(x.note, "Second pass after review feedback.");
  assert.deepStrictEqual(x.trace, { commits: [], pr: null });
  assert.deepStrictEqual(x.run, { started: "2026-11-10 09:15", ended: "2026-11-10 11:40", branch: "feat/retry" }, "back: fix branch handling does not become the branch");
  assert.strictEqual(facts(x), "branch feat/retry · started 2026-11-10 09:15 · ended 2026-11-10 11:40");
  assert.strictEqual(runCommand(x), "/medha-run task:retry-after-reject project:rej-proj");
});

t("INV-10/12: the rejected-list board: tabs, progress, activity", () => {
  const p = parseProject(readFx("rejected-list.md"), "rej-proj", "medha/rej-proj/project.md");
  assert.deepStrictEqual(tab([p], "in-progress", { owner: "agent" }).map((x) => x.slug), ["retry-after-reject"]);
  assert.deepStrictEqual(tab([p], "done").map((x) => x.slug), ["prep-step"]);
  assert.deepStrictEqual([pct(p), p.tasks.filter((x) => x.status === "review").length, open(p)], [50, 0, 1]);
  assert.strictEqual(ago(tab([p], "in-progress")[0].run.ended, new Date(2026, 10, 10, 11, 55)), "15m ago");
  const activity = p.tasks.map((x) => x.run.ended || x.run.started).sort().reverse();
  assert.deepStrictEqual(activity, ["2026-11-10 11:40", "2026-11-09 09:00"], "two rows, newest first");
});

t("INV-12: a two-word label joins the previous field, a colon outside the bold is no label", () => {
  const joined = only(tasksDoc(taskLine("x") + "\n  **Title:** Foo\n  **Depends on:** y"))[0];
  assert.strictEqual(joined.title, "Foo\n**Depends on:** y");
  const outside = only(tasksDoc(taskLine("z") + "\n  **Title**: Foo"))[0];
  assert.strictEqual(outside.title, "z", "**Title**: is not a field, so the title falls back to the slug");
});

t("INV-12: a blank line inside a block does not end the task, an unindented line does", () => {
  const x = only(tasksDoc(taskLine("x") + "\n  **Title:** A\n\n  **Description:** B\nProse.\n  **Note:** lost"))[0];
  assert.deepStrictEqual([x.title, x.description, x.note], ["A", "B", ""]);
});

// ---- INV-13 one Run, one Trace
t("INV-13: a second **Run:** replaces the first, so the binary must never write two", () => {
  const x = only(tasksDoc(taskLine("x") + "\n  **Run:** started 2026-12-09 09:00 · branch feat/first\n  **Run:** started 2026-12-09 10:00 · branch feat/second"))[0];
  assert.deepStrictEqual(x.run, { started: "2026-12-09 10:00", branch: "feat/second" });
});

// ---- INV-14 Run timestamps
t("INV-14: ago() reads minutes, hours and days and refuses what it cannot read", () => {
  const at = (h, m) => new Date(2026, 11, 9, h, m);
  assert.strictEqual(ago("2026-12-09 09:15", at(9, 30)), "15m ago");
  assert.strictEqual(ago("2026-12-09 09:15", at(11, 15)), "2h ago");
  assert.strictEqual(ago("2026-12-06 12:00", new Date(2026, 11, 9, 12, 0)), "3d ago");
  assert.strictEqual(ago("2026-12-09 10:00", at(9, 30)), "0m ago", "a future start is clamped");
  assert.strictEqual(ago("2026-12-09T09:15", at(9, 30)), "", "ISO T is not a Medha stamp");
  assert.strictEqual(ago("09:15", at(9, 30)), "", "a time alone is not a stamp");
  assert.strictEqual(ago(undefined, at(9, 30)), "");
});

t("INV-14: sortTasks puts review and done newest first and the rest by priority, then line", () => {
  const pr = parseProject(readFx("trace-pr-commit.md"), "trace-pr", "medha/trace-pr/project.md");
  const both = pr.tasks.map((x) => Object.assign({}, x, { status: "done" }));
  assert.deepStrictEqual(sortTasks(both, "done").map((x) => x.slug), ["pr-single-commit", "pr-multi-commit"]);
  assert.deepStrictEqual(sortTasks(both.slice().reverse(), "review").map((x) => x.slug), ["pr-single-commit", "pr-multi-commit"]);
  const mixed = only(tasksDoc([
    "- [ ] #task owner::agent status::backlog priority::low type::chore slug::low-first",
    "- [ ] #task owner::agent status::backlog priority::high type::chore slug::high-second",
    "- [ ] #task owner::agent status::backlog priority::high type::chore slug::high-third",
  ].join("\n")));
  assert.deepStrictEqual(sortTasks(mixed, "backlog").map((x) => x.slug), ["high-second", "high-third", "low-first"]);
});

// ---- INV-15 Trace
t("INV-15: the trace fixture keeps commits and PR; the engram key is not parsed", () => {
  const p = parseProject(readFx("trace-pr-commit.md"), "trace-pr", "medha/trace-pr/project.md");
  const [one, two] = p.tasks;
  assert.deepStrictEqual([one.slug, one.status, one.checked], ["pr-single-commit", "review", false]);
  assert.deepStrictEqual(one.run, { started: "2026-11-12 09:00", ended: "2026-11-12 10:15", branch: "feat/pr-trace" });
  // The spec expects trace.engram here; the plugin has no such key (parseTrace returns commits and pr only).
  assert.deepStrictEqual(one.trace, { commits: ["a1b2c3d"], pr: "42" });
  assert.deepStrictEqual([two.slug, two.status, two.checked], ["pr-multi-commit", "done", true]);
  assert.deepStrictEqual(two.run, { started: "2026-11-11 14:00", ended: "2026-11-11 15:30", branch: "fix/multi" });
  assert.deepStrictEqual(two.trace, { commits: ["0f1e2d3", "4c5b6a7"], pr: "108" });
  assert.strictEqual(facts(one), "branch feat/pr-trace · started 2026-11-12 09:00 · ended 2026-11-12 10:15 · 1 commits · PR #42");
  assert.strictEqual(facts(two), "branch fix/multi · started 2026-11-11 14:00 · ended 2026-11-11 15:30 · 2 commits · PR #108");
  assert.strictEqual(runCommand(one), "");
  assert.strictEqual(runCommand(two), "");
  const s = summarize([p]);
  assert.deepStrictEqual([s.projects, s.open, s.byStatus.review, s.byStatus.blocked, pct(p), open(p)], [1, 1, 1, 0, 50, 1]);
  assert.deepStrictEqual(tab([p], "review").map((x) => x.slug), ["pr-single-commit"]);
  assert.deepStrictEqual(tab([p], "done").map((x) => x.slug), ["pr-multi-commit"]);
});

t("INV-15: a commit needs lowercase hex ended by ' ·' or the end of the line", () => {
  assert.deepStrictEqual(traceOf("commits ABC1234").commits, []);
  assert.deepStrictEqual(traceOf("commits abc1234.").commits, []);
  assert.deepStrictEqual(traceOf("commit abc1234").commits, ["abc1234"]);
  assert.deepStrictEqual(traceOf("commits abc1234, def5678 · PR #9").commits, ["abc1234", "def5678"]);
  assert.deepStrictEqual(traceOf("commits abc1234 · lesson: [[notes/lessons#x]]").commits, ["abc1234"], "the lesson suffix does not break the commits");
  assert.deepStrictEqual(traceOf("commits abc1234, def5678 · PR #77 · lesson: [[notes/lessons#x]]").pr, "77");
  assert.strictEqual(traceOf("PR https://github.com/org/repo/pull/42").pr, null, "only 'PR #N' is a PR");
  assert.strictEqual(traceOf("PR #42 https://github.com/org/repo/pull/42").pr, "42");
});

// ---- INV-17 round trip, INV-18 skill command, INV-19 manifest
t("INV-17: addTask then removeTask returns the note to what it was, byte for byte", () => {
  const doc = readFx("crlf.md");
  const r = addTask(doc, { title: "Round trip" });
  assert.strictEqual(removeTask(r.text, r.slug), doc);
  const lf = readFx("unknown-frontmatter.md");
  const r2 = addTask(lf, { title: "Round trip" });
  assert.strictEqual(removeTask(r2.text, r2.slug).replace(/\s+$/, ""), lf.replace(/\s+$/, ""));
});

t("INV-18: a blocked task has no command, and the skill still documents the one the board copies", () => {
  const bySlug = (s) => atlas.tasks.find((x) => x.slug === s);
  assert.strictEqual(bySlug("attachment-quota").status, "blocked");
  assert.strictEqual(runCommand(bySlug("attachment-quota")), "");
  const skill = fs.readFileSync(path.join(__dirname, "../skills/medha-run/SKILL.md"), "utf8");
  assert.ok(skill.includes("/medha-run task:<slug> [project:<slug>]"), "the skill documents task:<slug> project:<slug>");
});

t("INV-19: versions.json has the manifest version, with the manifest's minAppVersion", () => {
  const m = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  const v = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "versions.json"), "utf8"));
  assert.strictEqual(v[m.version], m.minAppVersion);
});

// ---- Fixture: a task archived to logs/
ta("fixture archived-task: the board shows the kept tasks, never the archived one", async () => {
  const files = diskFiles(path.join(pfx, "archived-task"), "medha/archived-task");
  const v = makeVault(files);
  const projects = await v.load();
  assert.strictEqual(projects.length, 1);
  const p = projects[0];
  assert.deepStrictEqual([p.slug, p.name], ["archived-task", "Archived Board"]);
  assert.deepStrictEqual(v.reads, ["medha/archived-task/project.md"], "logs/ and notes/ are walked, never opened");
  assert.deepStrictEqual(p.tasks.map((x) => x.slug), ["kept-done", "next-up"]);
  assert.strictEqual(p.notes.length, 1);
  assert.deepStrictEqual([p.notes[0].title, p.notes[0].folder, p.notes[0].path], ["Lessons", "", "medha/archived-task/notes/lessons.md"]);
  assert.deepStrictEqual([tab([p], "done").length, tab([p], "backlog").length], [1, 1]);
  assert.strictEqual(pct(p), 50, "1 done of the 2 that are in project.md");
  assert.strictEqual(open(p), 1);
  const lines = files["medha/archived-task/project.md"].text.split("\n");
  for (const x of p.tasks) assert.match(lines[x.line], /^- \[[ x]\] #task /);
  assert.ok(!JSON.stringify(p).includes("Ship version one") && !p.tasks.some((x) => x.slug === "ship-v1"), "the archived task is nowhere on the board");
  const activity = p.tasks.filter((x) => x.run.ended || x.run.started).map((x) => x.title);
  assert.deepStrictEqual(activity, ["Keep recent done task visible"], "recent activity never shows the archived task");
});

(async () => {
  for (const [name, fn] of queued) {
    try {
      await fn();
    } catch (err) {
      console.error("FAIL " + name + "\n" + (err && err.stack ? err.stack : err));
      process.exit(1);
    }
    n++;
    console.log("ok   " + name);
  }
  console.log("plugin tests passed (" + n + ")");
})();
