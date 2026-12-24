"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const { parseProject, sortTasks, summarize, filterTasks, splitCode, slugify, uniqueSlug, safeText, buildTaskBlock, addTask, removeTask, runCommand, describeError, BoardView } = require("../plugin/main.js");
const { execFileSync, spawnSync } = require("child_process");
const os = require("os");
const { t, fx, finish } = require("./plugin-harness");

t("the two manifests are identical", () => {
  const a = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  const b = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "plugin", "manifest.json"), "utf8"));
  assert.deepStrictEqual(a, b);
});

t("the manifest is acceptable to the community directory", () => {
  const m = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  assert.match(m.id, /^[a-z0-9-]+$/);
  assert.ok(!m.id.includes("obsidian") && !m.name.toLowerCase().includes("obsidian"));
  assert.match(m.version, /^\d+\.\d+\.\d+$/);
  assert.ok(m.author && m.minAppVersion);
  assert.strictEqual(m.isDesktopOnly, false);
});

t("the description says what the plugin does, not where it lives", () => {
  const m = JSON.parse(fs.readFileSync(path.join(__dirname, "..", "manifest.json"), "utf8"));
  const d = m.description;
  assert.ok(!/obsidian/i.test(d), "the description must not name the app it lives in");
  assert.ok(!/\bthe app\b/i.test(d), 'the description must not lean on "the app"');
  assert.ok(d.length > 0 && d.length <= 250, "the description must fit the directory's field");
});


t("the board never enumerates the whole vault", () => {
  const src = fs.readFileSync(path.join(__dirname, "..", "plugin", "main.js"), "utf8");
  assert.ok(!/vault\.getMarkdownFiles\s*\(/.test(src), "getMarkdownFiles() returns the whole vault");
  assert.ok(!/vault\.getFiles\s*\(/.test(src), "getFiles() returns the whole vault");
});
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
  assert.match(src, /catch \(err\) \{[\s\S]{0,300}?continue;/, "loadProjects skips a broken file");
});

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
  fs.writeFileSync(
    path.join(tmp, "notes", "anti-vision.md"),
    "- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n" +
      "- 2026-12-01 · a board of tasks nobody dares to delete\n" +
      "- 2026-12-01 · a release note for a feature nobody uses\n",
  );
  fs.copyFileSync(
    path.join(__dirname, "fixtures", "with-notes", "notes", "taste.md"),
    path.join(tmp, "notes", "taste.md"),
  );
  const f = path.join(tmp, "project.md");
  const doc = "---\ntitle: P\nproject: p\nstatus: active\nrepo: /x\ntags:\n  - project\n---\n# P\n\n> one line\n\n---\n\n## Tasks\n";
  const r = addTask(addTask(doc, { title: "First thing", priority: "low" }).text, { title: "Use <branch-name> now", description: "With <x>" });
  fs.writeFileSync(f, r.text);
  const out = spawnSync(medha, ["lint", f], { encoding: "utf8" });
  assert.strictEqual(out.status, 0, out.stdout + out.stderr);
  assert.strictEqual((out.stdout + out.stderr).trim(), "");
  fs.rmSync(tmp, { recursive: true });
});

t("every Note and Notes line is kept, in file order", () => {
  const p = parseProject("- [ ] #task slug::a\n  **Note:** first\n  **Notes:** second\n  - third\n  **Note:** fourth\n" +
    "- [ ] #task slug::b\n  **Notes:** only\n", "x", "x");
  assert.deepStrictEqual(p.tasks.map((x) => x.note), ["first\nsecond\n- third\nfourth", "only"]);
});

t("an archived stub's finished date is the end date", () => {
  const p = parseProject("- [x] #task status::done slug::old\n  **Run:** finished 2026-12-01\n" +
    "- [x] #task status::done slug::new\n  **Run:** finished 2026-12-22 · harness:codex\n", "x", "x");
  assert.strictEqual(p.tasks[1].run.ended, "2026-12-22");
  assert.deepStrictEqual(sortTasks(p.tasks, "done").map((x) => x.slug), ["new", "old"]);
  const seen = [];
  const element = (opts = {}) => {
    seen.push(opts.text);
    return { createDiv: element, createSpan: element, createEl: (_, o) => element(o), appendText: (x) => seen.push(x) };
  };
  BoardView.prototype.activityCard(element(), p.tasks, new Date(2026, 11, 24));
  assert.ok(seen.includes("Agent finished ") && seen.indexOf("new") < seen.indexOf("old"), seen.join("|"));
});

finish("plugin tests passed");
