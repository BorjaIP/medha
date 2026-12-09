// Headless binary -> plugin parity: the compiled Rust `medha` writes a vault, and the Obsidian
// plugin's own functions read it back.
//
// The plugin reads <vault>/medha/<slug>/project.md and notes/*.md in plain JavaScript, with no
// CLI, Python or bash behind it. This suite drives every verb that exists today on a throwaway
// vault and parses what they wrote with plugin/main.js (parseProject, loadProjects, addTask,
// removeTask, summarize, sortTasks, ago, splitCode, runCommand), so any drift in the format the
// binary writes fails here, in CI, instead of on somebody's board.
//
// The invariants (INV-01..INV-19) are the ones of the Obsidian compatibility contract; the
// matching unit-level assertions live in tests/plugin-test.js and tests/vault-e2e.js.
//
// Usage: node tests/obsidian-parity.js [path/to/medha]
//        MEDHA_BIN=target/debug/medha node tests/obsidian-parity.js
"use strict";
const assert = require("assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { spawnSync } = require("child_process");

const repoRoot = path.join(__dirname, "..");
const plugin = require(path.join(repoRoot, "plugin", "main.js"));
const { parseProject, summarize, filterTasks, sortTasks, ago, splitCode, runCommand, addTask, removeTask } = plugin;

// ------------------------------------------------------------------ the binary

// Absolute, because every call runs from the sandbox and not from where the suite was started.
const bin = path.resolve(
  process.argv[2] ||
    process.env.MEDHA_BIN ||
    path.join(repoRoot, "target", "debug", process.platform === "win32" ? "medha.exe" : "medha")
);
try {
  fs.accessSync(bin, fs.constants.X_OK);
  if (!fs.statSync(bin).isFile()) throw new Error("not a file");
} catch (err) {
  console.log("FAIL medha binary not found: " + bin + " (run cargo build or set MEDHA_BIN)");
  process.exit(1);
}

// ------------------------------------------------------------------ the sandbox

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "medha-obsidian-parity-"));
const home = path.join(tmp, "home");
const xdgConfig = path.join(tmp, "xdg-config");
const xdgState = path.join(tmp, "xdg-state");
const vault = path.join(tmp, "vault");
const repo = path.join(tmp, "repo");
for (const d of [home, xdgConfig, xdgState, vault, repo]) fs.mkdirSync(d, { recursive: true });

const env = Object.assign({}, process.env, {
  HOME: home,
  USERPROFILE: home,
  APPDATA: xdgConfig,
  LOCALAPPDATA: xdgState,
  XDG_CONFIG_HOME: xdgConfig,
  XDG_STATE_HOME: xdgState,
  MEDHA_LOCK_DIR: path.join(tmp, "locks"),
  GIT_AUTHOR_NAME: "Parity Bot",
  GIT_AUTHOR_EMAIL: "parity@example.invalid",
  GIT_COMMITTER_NAME: "Parity Bot",
  GIT_COMMITTER_EMAIL: "parity@example.invalid",
  GIT_AUTHOR_DATE: "2026-12-09T08:00:00+0000",
  GIT_COMMITTER_DATE: "2026-12-09T08:00:00+0000",
  GIT_CONFIG_GLOBAL: os.devNull,
  GIT_CONFIG_NOSYSTEM: "1",
  GIT_TERMINAL_PROMPT: "0",
  NO_COLOR: "1",
});
for (const k of ["MEDHA_CONFIG", "MEDHA_VAULT", "MDN_NOW", "MEDHA_LOCK_TIMEOUT", "MEDHA_REPOS"]) delete env[k];

// ------------------------------------------------------------------ helpers

let checks = 0;
async function check(name, fn) {
  try {
    await fn();
  } catch (err) {
    console.log("FAIL " + name);
    console.log(err && err.stack ? err.stack : String(err));
    process.exitCode = 1;
    throw err;
  }
  checks++;
  console.log("ok   " + name);
}

function medha(args, { status = 0 } = {}) {
  const r = spawnSync(bin, args, { env, encoding: "utf8", cwd: tmp });
  if (r.error) throw r.error;
  assert.strictEqual(r.status, status, "medha " + args.join(" ") + " exited " + r.status + " (wanted " + status + ")\n" + r.stdout + r.stderr);
  r.json = () => JSON.parse(r.stdout);
  return r;
}

function git(args) {
  const r = spawnSync("git", ["-C", repo, ...args], { env, encoding: "utf8" });
  assert.strictEqual(r.status, 0, "git " + args.join(" ") + "\n" + r.stdout + r.stderr);
  return r.stdout.trim();
}

const bareLF = (s) => /(?<!\r)\n/.test(s);
const read = (f) => fs.readFileSync(f, "utf8");
const lineEnds = (s) => s.split(/\r?\n/);
const HEADER = /^- \[( |x)\] #task /;
const RESERVED = /\b(project|path|line|checked|fields|title|description|acceptance|note|run|trace)::/;

// The header line and the indented lines under it, the way a person reads one task.
function blockOf(text, slug) {
  const lines = lineEnds(text);
  const i = lines.findIndex((l) => /^- \[[ xX]\] #task /.test(l) && l.split(/\s+/).includes("slug::" + slug));
  if (i < 0) return null;
  let j = i + 1;
  while (j < lines.length && lines[j].trim() !== "" && /^\s/.test(lines[j])) j++;
  return lines.slice(i, j);
}

const parse = (file, slug) => parseProject(read(file), slug, "medha/" + slug + "/project.md");
const find = (p, slug) => {
  const t = p.tasks.find((x) => x.slug === slug);
  assert.ok(t, "task " + slug + " is not on the board");
  return t;
};
const count = (lines, re) => lines.filter((l) => re.test(l)).length;

// What an agent does by hand between `start` and `done`: it moves the task to review.
function toReview(file, slug) {
  const text = read(file);
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const i = lines.findIndex((l) => HEADER.test(l) && l.split(/\s+/).includes("slug::" + slug));
  assert.ok(i >= 0, slug + " not found");
  lines[i] = lines[i].replace("status::in-progress", "status::review");
  fs.writeFileSync(file, lines.join(eol));
}

// An Obsidian-shaped fake vault over a real folder: TFiles carry a stat, cachedRead takes a TFile.
function diskVault(root) {
  const index = new Map();
  const reads = [];
  const walk = (dir, rel) => {
    const children = [];
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const full = path.join(dir, e.name);
      const r = rel + "/" + e.name;
      let node;
      if (e.isDirectory()) {
        node = { path: r, children: [] };
        index.set(r, node);
        node.children = walk(full, r);
      } else if (e.name.endsWith(".md")) {
        node = { path: r, text: fs.readFileSync(full, "utf8"), stat: { mtime: fs.statSync(full).mtimeMs } };
        index.set(r, node);
      } else continue;
      children.push(node);
    }
    return children;
  };
  const top = { path: "medha", children: [] };
  index.set("medha", top);
  top.children = walk(path.join(root, "medha"), "medha");
  const inst = Object.create(plugin.prototype);
  inst.settings = { root: "medha", project: "all", owner: "agent" };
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
  return { reads, index, load: () => plugin.prototype.loadProjects.call(inst) };
}

function walkFiles(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, e.name);
    if (e.isDirectory()) walkFiles(full, out);
    else out.push(full);
  }
  return out;
}

// ------------------------------------------------------------------ the scenario

(async () => {
  const stamp = (hhmm) => "2026-12-09 " + hhmm;
  const fixedNow = new Date(2026, 11, 9, 9, 30);

  // A git repository on feat/parity with two commits after the base the trace starts from.
  let sha1;
  let sha2;
  await check("trace start/finish report the lowercase hex commits the board will parse", async () => {
    git(["init", "-q"]);
    git(["symbolic-ref", "HEAD", "refs/heads/feat/parity"]);
    fs.writeFileSync(path.join(repo, "README.md"), "base\n");
    git(["add", "README.md"]);
    git(["commit", "-q", "-m", "base"]);
    const started = medha(["trace", "start", repo, "--now", stamp("08:00")]).stdout;
    assert.match(started, /^branch=feat\/parity$/m);
    const base = started.match(/^base=(\S*)$/m)[1];
    assert.match(base, /^[0-9a-f]{7,}$/);
    const startFile = path.join(tmp, "trace-start.txt");
    fs.writeFileSync(startFile, started);
    for (const n of ["one", "two"]) {
      fs.writeFileSync(path.join(repo, n + ".txt"), n + "\n");
      git(["add", n + ".txt"]);
      git(["commit", "-q", "-m", "add " + n]);
    }
    const finished = medha(["trace", "finish", repo, base, startFile, "--slug", "close-me", "--now", stamp("11:15")]).stdout;
    const commits = finished.match(/^commits=(.*)$/m)[1].split(",");
    assert.strictEqual(commits.length, 2);
    for (const c of commits) assert.match(c, /^[0-9a-f]{7,}$/, "a commit is lowercase hex");
    [sha1, sha2] = commits;
    assert.notStrictEqual(sha1, sha2);
  });

  // ---- the vault the plugin will read
  const medhaDir = path.join(vault, "medha");
  const atlasDir = path.join(medhaDir, "atlas");
  const atlasMd = path.join(atlasDir, "project.md");
  const crlfDir = path.join(medhaDir, "crlf-proj");
  const crlfMd = path.join(crlfDir, "project.md");
  const write = (f, text) => {
    fs.mkdirSync(path.dirname(f), { recursive: true });
    fs.writeFileSync(f, text);
  };

  const atlasSeed = `---
title: Atlas Parity
project: atlas
status: active
repo: ${repo}
tags:
  - project
---
# Atlas Parity

> Seeded for the Obsidian parity run.

## Tasks

- [ ] #task owner::agent status::backlog priority::high type::feature slug::start-me blocked_by::other milestone::v1 touch::src/cli.rs budget::80k,25m,3a,120c
  **Title:** Start this task from the binary
  **Description:** The board must show it in progress with one Run line.

- [ ] #task owner::agent status::review priority::medium type::fix slug::close-me
  **Title:** Close this task from the binary
  **Run:** started 2026-12-09 09:00 · ended 2026-12-09 11:15 · branch feat/parity
  **Trace:** commits ${sha1}

- [ ] #task owner::agent status::review priority::medium type::fix slug::reopen-me
  **Title:** Send this task back
  **Run:** started 2026-12-09 08:00 · ended 2026-12-09 08:45 · branch feat/reopen
  **Trace:** commit ${sha1}

- [x] #task owner::agent status::done priority::low type::chore slug::archive-me
  **Title:** Move this task to the log
  **Run:** started 2026-12-08 09:00 · ended 2026-12-08 10:00 · branch chore/archive
  **Trace:** commits ${sha1}

- [ ] #task owner::agent status::backlog priority::medium type::research slug::cycle-me blocked_by::start-me milestone::v2 touch::plugin/main.js budget::10k,5m,1a,10c
  **Title:** Go round the whole life cycle
  **Description:** Start twice, send back, start again, close.
`;
  const crlfSeed = `---
title: Windows Parity
project: crlf-proj
status: active
repo: ${repo}
tags:
  - project
---
# Windows Parity

> Written with CRLF, the way a Windows vault arrives through Syncthing.

## Tasks

- [ ] #task owner::agent status::backlog priority::medium type::feature slug::crlf-work
  **Title:** Start work on a CRLF note
  **Description:** Every line the binary writes must end in CRLF.

- [ ] #task owner::agent status::review priority::low type::chore slug::crlf-done
  **Title:** Close a CRLF task
  **Run:** started 2026-12-09 08:00 · ended 2026-12-09 08:30 · branch fix/crlf
  **Trace:** commits ${sha1}
`.replace(/\n/g, "\r\n");

  let caseSensitive = true;
  await check("the vault is seeded: two projects, reserved folders and look-alike files", async () => {
    write(atlasMd, atlasSeed);
    write(crlfMd, crlfSeed);
    // INV-03: folders that are not projects.
    write(path.join(medhaDir, "sessions", "hermes", "2026-12-09.md"), "# session\n");
    write(path.join(medhaDir, "journal", "2026-12-09.md"), "# journal\n");
    write(path.join(medhaDir, "inbox", "capture.md"), "# capture\n");
    write(path.join(medhaDir, "templates", "Project.md"), "# template\n");
    // INV-01: files that must not be read as a board.
    write(path.join(atlasDir, "nested", "project.md"), atlasSeed.replace("project: atlas", "project: nested"));
    write(path.join(atlasDir, "board.md"), atlasSeed);
    write(path.join(medhaDir, "upper", "PROJECT.md"), atlasSeed);
    if (fs.existsSync(path.join(medhaDir, "upper", "project.md"))) {
      caseSensitive = false; // this file system folds case: PROJECT.md *is* project.md here
      fs.rmSync(path.join(medhaDir, "upper"), { recursive: true });
    }
    // INV-04: notes, one older than anything the binary will write, one with the wrong case.
    write(path.join(atlasDir, "notes", "architecture.md"), "# Architecture\n\nOlder note.\n");
    fs.utimesSync(path.join(atlasDir, "notes", "architecture.md"), new Date("2026-11-01T00:00:00Z"), new Date("2026-11-01T00:00:00Z"));
    write(path.join(atlasDir, "notes", "UPPER.MD"), "# Upper\n");
    // The files the binary uses and the plugin ignores.
    write(path.join(atlasDir, "verify.md"), "# command: nothing yet\n");
    write(path.join(atlasDir, "loop.md"), "# loop\n");
    // The binary only works in a vault the config names.
    const configPath = medha(["config", "path"]).stdout.trim();
    write(configPath, "vault: " + vault + "\n");
    assert.ok(configPath.startsWith(xdgConfig) || process.platform === "win32", "the config lives in the sandbox: " + configPath);
  });

  await check("INV-02/03: status sees the same projects the plugin will, and the reserved folders are not projects", async () => {
    const s = medha(["--vault", vault, "--json", "status"]).json();
    assert.strictEqual(s.ok, true, JSON.stringify(s.problems));
    assert.deepStrictEqual(s.projects.map((p) => p.project).sort(), ["atlas", "crlf-proj"]);
    for (const reserved of ["sessions", "journal", "inbox", "templates"]) {
      assert.ok(s.not_a_project.includes(reserved), reserved + " is not a project");
    }
    if (caseSensitive) assert.ok(s.not_a_project.includes("upper"), "PROJECT.md does not make a project");
  });

  // ---- medha start
  await check("INV-08/10/13/14/16/18: start moves the task, stamps one Run, waives the baseline and keeps the tokens", async () => {
    medha(["start", atlasMd, "start-me", "started 2026-12-09 09:00 · branch feat/start", "--no-baseline", "waive <tag>", "--now", stamp("09:00")]);
    medha(["start", atlasMd, "start-me", "--now", stamp("09:05")]); // idempotent: no second Run
    const text = read(atlasMd);
    const t = find(parse(atlasMd, "atlas"), "start-me");
    assert.deepStrictEqual([t.status, t.checked], ["in-progress", false]);
    assert.strictEqual(t.run.started, "2026-12-09 09:00");
    assert.strictEqual(t.run.branch, "feat/start");
    assert.strictEqual(t.run.ended, undefined);
    assert.strictEqual(ago(t.run.started, fixedNow), "30m ago");
    assert.strictEqual(runCommand(t), "/medha-run task:start-me project:atlas");
    assert.deepStrictEqual([t.blocked_by, t.milestone, t.touch, t.budget], ["other", "v1", "src/cli.rs", "80k,25m,3a,120c"]);
    const block = blockOf(text, "start-me");
    assert.strictEqual(count(block, /^  \*\*Run:\*\*/), 1, "one Run line after two starts");
    const baseline = block.find((l) => l.startsWith("  **Baseline:**"));
    assert.ok(baseline && baseline.includes("`<tag>`"), "the waiver is wrapped in backticks: " + baseline);
    assert.strictEqual(block[0].match(/blocked_by::.*$/)[0], "blocked_by::other milestone::v1 touch::src/cli.rs budget::80k,25m,3a,120c");
  });

  // ---- medha done
  await check("INV-11/13/14/15/16: done closes in one step, keeps one Run and one Trace, and writes the lesson", async () => {
    medha([
      "done", atlasMd, "close-me",
      "--run", "started 2026-12-09 09:00 · ended 2026-12-09 11:30 · branch feat/parity",
      "--trace", "commits " + sha1 + ", " + sha2 + " · PR #77",
      "--note", "Check <div> and <https://example.com>",
      "--lesson", "Wrap <token> safely in lessons.",
      "--now", stamp("11:30"),
    ]);
    const text = read(atlasMd);
    const header = blockOf(text, "close-me")[0];
    assert.match(header, /^- \[x\] #task /, "the checkbox and the status change together");
    assert.ok(header.includes("status::done"));
    const p = parse(atlasMd, "atlas");
    const t = find(p, "close-me");
    assert.deepStrictEqual([t.checked, t.status], [true, "done"]);
    assert.deepStrictEqual(t.run, { started: "2026-12-09 09:00", ended: "2026-12-09 11:30", branch: "feat/parity" });
    assert.deepStrictEqual(t.trace.commits, [sha1, sha2], "the lesson link does not break the commit list");
    assert.strictEqual(t.trace.pr, "77");
    assert.ok(blockOf(text, "close-me").some((l) => l.endsWith(" · lesson: [[notes/lessons#close-me]]")), "the lesson link ends the Trace");
    assert.strictEqual(runCommand(t), "");
    const parts = splitCode(t.note);
    assert.ok(parts.some((x) => x.code && x.text === "<div>"), "<div> shows as code");
    assert.ok(t.note.includes("<https://example.com>") && !splitCode(t.note).some((x) => x.code && x.text.includes("https")), "an autolink stays plain");
    const lessons = read(path.join(atlasDir, "notes", "lessons.md"));
    assert.ok(lessons.includes("`<token>`") && lessons.includes("`close-me`"), lessons);
    const block = blockOf(text, "close-me");
    assert.ok(count(block, /^  \*\*Run:\*\*/) <= 1 && count(block, /^  \*\*Trace:\*\*/) <= 1);
    // INV-14: the done tab is newest first by the end of the run.
    assert.deepStrictEqual(sortTasks(p.tasks.filter((x) => x.status === "done"), "done").map((x) => x.slug), ["close-me", "archive-me"]);
  });

  await check("INV-11/16: done --reopen sends the task back, keeps Run and Trace, and wraps the reason", async () => {
    medha(["done", atlasMd, "reopen-me", "--reopen", "fix <edge> branch handling", "--now", stamp("11:35")]);
    const text = read(atlasMd);
    const header = blockOf(text, "reopen-me")[0];
    assert.match(header, /^- \[ \] #task /);
    assert.ok(header.includes("status::in-progress"));
    const t = find(parse(atlasMd, "atlas"), "reopen-me");
    assert.deepStrictEqual([t.status, t.checked], ["in-progress", false]);
    assert.strictEqual(t.run.branch, "feat/reopen");
    assert.deepStrictEqual(t.trace.commits, [sha1]);
    assert.strictEqual(t.note, "Reopened: fix `<edge>` branch handling");
    assert.strictEqual(runCommand(t), "/medha-run task:reopen-me project:atlas");
    assert.ok(splitCode(t.note).some((x) => x.code && x.text === "<edge>"));
  });

  await check("INV-10/11/13: a task goes start, start, review, reopen, start, review, done and keeps one Run and one Trace", async () => {
    medha(["start", atlasMd, "cycle-me", "started 2026-12-09 10:00 · branch feat/cycle", "--no-baseline", "waive cycle", "--now", stamp("10:00")]);
    medha(["start", atlasMd, "cycle-me", "--now", stamp("10:05")]);
    toReview(atlasMd, "cycle-me");
    medha(["done", atlasMd, "cycle-me", "--reopen", "needs another pass", "--now", stamp("10:30")]);
    medha(["start", atlasMd, "cycle-me", "--now", stamp("10:35")]);
    toReview(atlasMd, "cycle-me");
    medha([
      "done", atlasMd, "cycle-me",
      "--run", "started 2026-12-09 10:00 · ended 2026-12-09 11:45 · branch feat/cycle",
      "--trace", "commit " + sha2,
      "--lesson", "A second start must not add a second Run.",
      "--now", stamp("11:45"),
    ]);
    const text = read(atlasMd);
    const block = blockOf(text, "cycle-me");
    assert.strictEqual(count(block, /^  \*\*Run:\*\*/), 1);
    assert.strictEqual(count(block, /^  \*\*Trace:\*\*/), 1);
    assert.strictEqual(count(block, /^  \*\*Baseline:\*\*/), 1);
    assert.match(block[0], /^- \[x\] #task .*status::done/);
    assert.ok(block[0].includes("blocked_by::start-me milestone::v2 touch::plugin/main.js budget::10k,5m,1a,10c"), "the tokens survive start, reopen and done: " + block[0]);
    const t = find(parse(atlasMd, "atlas"), "cycle-me");
    assert.deepStrictEqual(t.run, { started: "2026-12-09 10:00", ended: "2026-12-09 11:45", branch: "feat/cycle" });
    assert.deepStrictEqual(t.trace.commits, [sha2]);
  });

  // ---- medha log archive
  await check("INV-07/08: log archive moves a done task to logs/ and every other line number stays right", async () => {
    medha(["log", "archive", atlasDir, atlasMd, "archive-me", "--now", stamp("12:00")]);
    const text = read(atlasMd);
    const p = parse(atlasMd, "atlas");
    assert.ok(!p.tasks.some((x) => x.slug === "archive-me"), "the board no longer lists it");
    const log = read(path.join(atlasDir, "logs", "2026-12.md"));
    assert.ok(log.includes("## 2026-12-09 12:00 · archived · archive-me"), log);
    const lines = lineEnds(text);
    for (const t of p.tasks) assert.match(lines[t.line], HEADER, t.slug + " line " + t.line);
    assert.deepStrictEqual(p.tasks.map((x) => x.slug).sort(), ["close-me", "cycle-me", "reopen-me", "start-me"]);
  });

  // ---- the plugin writes, the binary reads, the binary writes, the plugin deletes
  await check("INV-07/12/16/17: plugin.addTask, medha index/status/done and plugin.removeTask agree", async () => {
    let text = read(atlasMd);
    text = addTask(text, { title: "Personal close", priority: "low", type: "chore" }).text;
    text = addTask(text, { title: "Personal delete", description: "Remove <angle> later", priority: "medium", type: "chore" }).text;
    fs.writeFileSync(atlasMd, text);
    assert.strictEqual((text.match(/^## Tasks\s*$/gm) || []).length, 1, "a single ## Tasks");
    assert.ok(text.includes("`<angle>`"), "the plugin wraps the tag-like text");

    const idx = medha(["--json", "index", atlasMd]).json();
    assert.deepStrictEqual(idx.mine.map((x) => x.slug).sort(), ["personal-close", "personal-delete"]);
    assert.strictEqual(idx.total, parse(atlasMd, "atlas").tasks.length);
    assert.strictEqual(medha(["--vault", vault, "--json", "status"]).json().ok, true);

    const before = blockOf(read(atlasMd), "personal-delete");
    medha(["done", atlasMd, "personal-close", "--now", stamp("12:10")]);
    const closed = find(parse(atlasMd, "atlas"), "personal-close");
    assert.deepStrictEqual([closed.checked, closed.status, closed.owner], [true, "done", "me"]);
    assert.deepStrictEqual(blockOf(read(atlasMd), "personal-delete"), before, "the neighbour is byte for byte the same");

    const removed = removeTask(read(atlasMd), "personal-delete");
    fs.writeFileSync(atlasMd, removed);
    assert.strictEqual(blockOf(removed, "personal-delete"), null);
    assert.ok(!removed.includes("Remove `<angle>` later"), "no orphaned line is left behind");
    const p = parse(atlasMd, "atlas");
    assert.deepStrictEqual(p.tasks.map((x) => x.slug), ["start-me", "close-me", "reopen-me", "cycle-me", "personal-close"]);
    const after = medha(["--json", "index", atlasMd]).json();
    assert.strictEqual(after.total, p.tasks.length, "index and the plugin count the same tasks");
    const board = summarize([p]).byStatus;
    for (const [status, n] of Object.entries(after.counts)) assert.strictEqual(board[status], n, "index and summarize agree on " + status);
  });

  // ---- CRLF, end to end
  await check("INV-05: a CRLF note stays CRLF through start, done, archive and the plugin's own writers", async () => {
    medha(["start", crlfMd, "crlf-work", "--now", stamp("09:00")]);
    medha(["done", crlfMd, "crlf-done", "--lesson", "Preserve CRLF on close.", "--now", stamp("09:30")]);
    medha(["log", "archive", crlfDir, crlfMd, "crlf-done", "--now", stamp("09:40")]);
    const raw = read(crlfMd);
    assert.ok(raw.includes("\r\n") && !bareLF(raw), "the binary kept CRLF on every line");
    assert.strictEqual(fs.readFileSync(crlfMd)[0], 0x2d, "no BOM");
    const p = parse(crlfMd, "crlf-proj");
    assert.deepStrictEqual(p.tasks.map((x) => [x.slug, x.status]), [["crlf-work", "in-progress"]]);
    for (const t of p.tasks) for (const k of ["title", "description", "slug"]) assert.ok(!/\r/.test(t[k]), k + " has a \\r");
    const added = addTask(raw, { title: "Windows follow up" });
    assert.ok(!bareLF(added.text), "plugin.addTask keeps CRLF");
    fs.writeFileSync(crlfMd, added.text);
    medha(["--json", "index", crlfMd]);
    const removed = removeTask(read(crlfMd), added.slug);
    assert.ok(!bareLF(removed), "plugin.removeTask keeps CRLF");
    fs.writeFileSync(crlfMd, removed);
    assert.strictEqual(parse(crlfMd, "crlf-proj").tasks.length, 1);
  });

  // ---- the shape of every note the binary touched
  await check("INV-05/06/07/08/09/10/11/12/13: every project.md the binary wrote follows the contract", async () => {
    for (const file of [atlasMd, crlfMd]) {
      const slug = path.basename(path.dirname(file));
      const buf = fs.readFileSync(file);
      const text = buf.toString("utf8");
      const lines = lineEnds(text);
      assert.strictEqual(buf[0], 0x2d, slug + ": starts with - (no BOM)");
      assert.strictEqual(lines[0], "---", slug + ": opening fence");
      const close = lines.indexOf("---", 1);
      assert.ok(close > 0, slug + ": closing fence, exact");
      for (const key of ["title", "status", "repo", "project"]) {
        const l = lines.slice(1, close).find((x) => x.startsWith(key + ":"));
        assert.ok(l && !/^\w+:\s*["']/.test(l) && !/#/.test(l), slug + ": " + key + " is a plain scalar: " + l);
      }
      assert.strictEqual(count(lines, /^## Tasks\s*$/), 1, slug + ": one ## Tasks");

      const p = parseProject(text, slug, "medha/" + slug + "/project.md");
      assert.strictEqual(p.name.includes('"'), false);
      const seen = new Set();
      for (const t of p.tasks) {
        assert.match(lines[t.line], HEADER, slug + ": line " + t.line + " is the header of " + t.slug);
        assert.ok(lines[t.line].split(/\s+/).includes("slug::" + t.slug), slug + ": line points at " + t.slug);
        assert.ok(["agent", "me"].includes(t.owner), t.slug + " owner " + t.owner);
        assert.ok(["backlog", "in-progress", "review", "done", "blocked"].includes(t.status), t.slug + " status " + t.status);
        assert.ok(["high", "medium", "low"].includes(t.priority), t.slug + " priority " + t.priority);
        assert.ok(["feature", "fix", "research", "review", "chore"].includes(t.type), t.slug + " type " + t.type);
        assert.match(t.slug, /^[a-z0-9]+(-[a-z0-9]+)*$/);
        assert.ok(!seen.has(t.slug), "duplicate slug " + t.slug);
        seen.add(t.slug);
        assert.strictEqual(t.checked, t.status === "done", t.slug + ": the checkbox and status::done go together");
        assert.ok(!RESERVED.test(lines[t.line]), t.slug + ": a reserved property name in the header");
      }
      const board = summarize([p]);
      assert.strictEqual(Object.values(board.byStatus).reduce((a, b) => a + b, 0), p.tasks.length, "every task is on a tab");

      // Task blocks: exact two-space indent, no blank line inside, one Run, one Trace, plain labels.
      for (let i = 0; i < lines.length; i++) {
        if (!HEADER.test(lines[i])) continue;
        let j = i + 1;
        const body = [];
        while (j < lines.length && lines[j].trim() !== "") { body.push(lines[j]); j++; }
        for (const l of body) {
          assert.ok(/^  \S/.test(l), slug + ": a block line is indented by exactly two spaces: " + JSON.stringify(l));
          assert.ok(!/^\s+\*\*\w+\*\*:/.test(l), slug + ": colon outside the bold: " + l);
          assert.ok(!/^\s+\*\*[A-Za-z]+[- ][A-Za-z]+:\*\*/.test(l), slug + ": a two-word label: " + l);
        }
        assert.ok(count(body, /^  \*\*Run:\*\*/) <= 1, slug + ": at most one Run");
        assert.ok(count(body, /^  \*\*Trace:\*\*/) <= 1, slug + ": at most one Trace");
        let k = j;
        while (k < lines.length && lines[k].trim() === "") k++;
        assert.ok(k >= lines.length || !/^\s/.test(lines[k]), slug + ": a blank line inside the block of line " + i);
      }
    }
  });

  // ---- what the plugin makes of the whole vault
  await check("INV-01/02/03/04: the plugin loads exactly the two projects, with the notes newest first", async () => {
    const v = diskVault(vault);
    const projects = await v.load();
    assert.deepStrictEqual(projects.map((p) => p.slug).sort(), ["atlas", "crlf-proj"]);
    assert.deepStrictEqual(v.reads.slice().sort(), ["medha/atlas/project.md", "medha/crlf-proj/project.md"], "nothing else is opened: no logs/, loop.md, verify.md, sessions/");
    const atlas = projects.find((p) => p.slug === "atlas");
    assert.deepStrictEqual(atlas.notes.map((r) => r.title), ["Lessons", "Architecture"], "the lesson the binary just wrote is first; UPPER.MD is skipped");
    for (const p of projects) {
      for (const r of p.notes) assert.ok(r.path.startsWith("medha/" + p.slug + "/notes/"), r.path);
      assert.ok(!p.tasks.some((t) => /^(sessions|journal|inbox|templates)$/.test(t.slug)));
    }
    const s = medha(["--vault", vault, "--json", "status"]).json();
    assert.deepStrictEqual(s.projects.map((p) => p.project).sort(), projects.map((p) => p.slug).sort(), "status and the plugin name the same projects");
    for (const p of projects) {
      const row = s.projects.find((x) => x.project === p.slug);
      assert.strictEqual(row.total, p.tasks.length, p.slug + ": status and the plugin count the same tasks");
    }
  });

  await check("INV-09/14: summarize, filterTasks and sortTasks work across all five statuses", async () => {
    const projects = await diskVault(vault).load();
    const stats = summarize(projects);
    const all = projects.reduce((n, p) => n + p.tasks.length, 0);
    assert.strictEqual(Object.values(stats.byStatus).reduce((a, b) => a + b, 0), all);
    for (const status of ["review", "in-progress", "backlog", "blocked", "done"]) {
      for (const owner of ["all", "agent", "me"]) {
        const rows = sortTasks(filterTasks(projects.flatMap((p) => p.tasks), { owner, project: "all", query: "" }).filter((t) => t.status === status), status);
        assert.ok(Array.isArray(rows));
      }
    }
  });

  await check("INV-17: nothing but .md files is left in the vault, no ~syncthing~ or .tmp staging", async () => {
    const stray = walkFiles(vault).filter((f) => /~syncthing~|\.tmp$|\.lock$/i.test(path.basename(f)));
    assert.deepStrictEqual(stray, []);
  });

  await check("vault-e2e.js passes on the vault the binary wrote", async () => {
    const r = spawnSync(process.execPath, [path.join(__dirname, "vault-e2e.js"), vault], { encoding: "utf8" });
    assert.strictEqual(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /vault-e2e\.js passed/);
  });

  console.log("obsidian-parity.js passed (" + checks + " checks)");
})()
  .catch(() => {
    process.exitCode = 1;
  })
  .finally(() => {
    fs.rmSync(tmp, { recursive: true, force: true });
  });
