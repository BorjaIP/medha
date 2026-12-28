"use strict";
const assert = require("assert");
const fs = require("fs");
const os = require("os");
const path = require("path");

const repo = path.join(__dirname, "..");
const plugin = require(path.join(repo, "plugin", "main.js"));
const { BoardView, parseProject, summarize, filterTasks, sortTasks } = plugin;
const { t, finish } = require("./plugin-harness");

const STATUSES = ["review", "in-progress", "backlog", "blocked", "done"];
const CANDIDATE = /^- \[.\] #task\b/;
const TASK_LINE = /^- \[[ xX]\] #task\b/;

class FakeEl {
  constructor(opts = {}) { this.said = [opts.text || ""]; }
  createDiv(opts) { const el = new FakeEl(opts); this.said.push(el); return el; }
  createSpan(opts) { return this.createDiv(opts); }
  createEl(_tag, opts) { return this.createDiv(opts); }
  appendText(text) { this.said.push(text); }
  texts() { return this.said.flatMap((x) => (x instanceof FakeEl ? x.texts() : x)).filter(Boolean); }
}

function projectFiles(vault) {
  const root = path.join(vault, "medha");
  let entries;
  try {
    entries = fs.readdirSync(root, { withFileTypes: true });
  } catch (err) {
    throw new Error(root + ": not a Medha vault, it has no medha/ folder");
  }
  const files = entries
    .filter((entry) => entry.isDirectory())
    .map((entry) => path.join(root, entry.name, "project.md"))
    .filter((file) => fs.existsSync(file));
  if (!files.length) throw new Error(root + ": it holds no <project>/project.md");
  return files;
}

function audit(file) {
  const text = fs.readFileSync(file, "utf8");
  if (!text.trim()) throw new Error(file + ": the project.md is empty");
  const lines = text.split(/\r?\n/);
  if (lines[0] !== "---" || lines.indexOf("---", 1) < 0) {
    throw new Error(file + ": the project.md has no frontmatter");
  }
  const project = parseProject(text, path.basename(path.dirname(file)), file);
  const dropped = lines.findIndex((line) => CANDIDATE.test(line) && !TASK_LINE.test(line));
  if (dropped >= 0) {
    throw new Error(file + ":" + (dropped + 1) + ": a task the board would drop: " + lines[dropped].trim());
  }
  return project;
}

function tempVault(files) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "medha-vault-"));
  for (const [rel, text] of Object.entries(files)) {
    const file = path.join(dir, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, text);
  }
  return dir;
}

function diskVault(vault) {
  const index = new Map();
  const walk = (dir, rel) => {
    const children = [];
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const childRel = rel + "/" + entry.name;
      if (entry.isDirectory()) {
        const node = { path: childRel, children: [] };
        index.set(childRel, node);
        node.children = walk(path.join(dir, entry.name), childRel);
        children.push(node);
      } else if (entry.name.endsWith(".md")) {
        const node = { path: childRel, text: fs.readFileSync(path.join(dir, entry.name), "utf8") };
        index.set(childRel, node);
        children.push(node);
      }
    }
    return children;
  };
  const root = { path: "medha", children: [] };
  index.set("medha", root);
  root.children = walk(path.join(vault, "medha"), "medha");
  return {
    getAbstractFileByPath: (target) => index.get(target) || null,
    cachedRead: async (file) => {
      if (!file || typeof file === "string") throw new Error("the board must read a TFile, not a " + typeof file);
      return file.text;
    },
  };
}

async function load(vault) {
  const instance = Object.create(plugin.prototype);
  instance.settings = { root: "medha" };
  instance.app = { vault: diskVault(vault) };
  return plugin.prototype.loadProjects.call(instance);
}

class FakeScreen extends FakeEl {
  createDiv(opts) { const el = new FakeScreen(opts); this.said.push(el); return el; }
  empty() { this.said = []; }
  querySelector() { return null; }
}

async function boardWithOneBroken() {
  const vault = tempVault(Object.fromEntries(["alpha", "beta", "gamma"].map((slug) =>
    ["medha/" + slug + "/project.md", GOOD.replace("title: Sample", "title: Name " + slug)])));
  const disk = diskVault(vault);
  const instance = Object.create(plugin.prototype);
  instance.settings = { root: "medha", owner: "agent", tab: "backlog", project: "all" };
  instance.app = { vault: Object.assign({}, disk, {
    cachedRead: async (file) => {
      if (file.path === "medha/gamma/project.md") throw new Error("EACCES: unreadable");
      return disk.cachedRead(file);
    },
  }) };
  const view = Object.create(BoardView.prototype);
  Object.assign(view, { plugin: instance, contentEl: new FakeScreen(), projects: [], expanded: new Set(), query: "", error: "" });
  const report = console.error;
  console.error = () => {};
  await view.refresh();
  console.error = report;
  fs.rmSync(vault, { recursive: true, force: true });
  return view.contentEl.texts();
}

const GOOD = [
  "---", "title: Sample", "project: sample", "status: active", "---", "", "# Sample", "", "## Tasks", "",
  "- [ ] #task owner::agent status::backlog priority::low type::chore slug::one",
  "  **Title:** One",
  "",
].join("\n");

t("a well-formed project.md parses", () => {
  const vault = tempVault({ "medha/sample/project.md": GOOD });
  const [project] = projectFiles(vault).map(audit);
  assert.strictEqual(project.slug, "sample");
  assert.strictEqual(project.tasks.length, 1);
  fs.rmSync(vault, { recursive: true, force: true });
});

t("a project.md without frontmatter fails with its path", () => {
  const text = "## Tasks\n\n- [ ] #task owner::me status::backlog priority::low type::chore slug::a\n";
  const vault = tempVault({ "medha/broken/project.md": text });
  const [file] = projectFiles(vault);
  assert.throws(() => audit(file), (err) => /has no frontmatter/.test(err.message) && err.message.includes(file));
  fs.rmSync(vault, { recursive: true, force: true });
});

t("a task the parser drops fails with its path and line", () => {
  const text = GOOD.replace("- [ ] #task", "- [/] #task");
  const line = text.split("\n").findIndex((l) => l.includes("- [/]")) + 1;
  const vault = tempVault({ "medha/broken/project.md": text });
  const [file] = projectFiles(vault);
  assert.throws(() => audit(file), (err) => /would drop/.test(err.message) && err.message.includes(file + ":" + line));
  fs.rmSync(vault, { recursive: true, force: true });
});

t("an empty project.md fails with its path", () => {
  const vault = tempVault({ "medha/empty/project.md": "  \n" });
  const [file] = projectFiles(vault);
  assert.throws(() => audit(file), (err) => /is empty/.test(err.message) && err.message.includes(file));
  fs.rmSync(vault, { recursive: true, force: true });
});

t("a folder with no project.md fails with its path", () => {
  const vault = tempVault({ "medha/empty/notes/x.md": "x\n" });
  assert.throws(() => projectFiles(vault), (err) => /holds no <project>\/project\.md/.test(err.message));
  fs.rmSync(vault, { recursive: true, force: true });
});

(async () => {
  const vault = process.env.MEDHA_VAULT;
  if (vault) {
    t("every project.md of " + vault + " parses", () => {
      const projects = projectFiles(vault).map(audit);
      const total = projects.reduce((n, p) => n + p.tasks.length, 0);
      const counts = projects.map((p) => p.slug + "=" + p.tasks.length).join(" ");
      console.log("     " + projects.length + " projects, " + total + " tasks: " + counts);
      assert.ok(projects.length > 0);
    });
  } else {
    console.log("skip the real vault: MEDHA_VAULT is unset");
  }

  const sample = vault || path.join(repo, "examples", "demo");
  const loaded = await load(sample);
  const partial = await boardWithOneBroken();

  t("one unreadable project leaves the others on the board and is named in the banner", () => {
    assert.ok(partial.includes("Name alpha") && partial.includes("Name beta"), "the readable projects are not listed");
    assert.ok(!partial.includes("Name gamma"));
    assert.ok(partial.includes("Some projects could not be read"));
    assert.ok(partial.includes("Missing from the board: gamma"), "the banner does not name the broken project");
    assert.ok(partial.some((line) => line.includes("medha/gamma/project.md: EACCES: unreadable")));
    assert.ok(!partial.includes("The board could not be read"));
  });

  t("the view data pipeline turns " + sample + " into task rows", () => {
    assert.deepStrictEqual(loaded.failed, []);
    const all = loaded.flatMap((p) => p.tasks);
    assert.ok(loaded.length > 0, "the board loaded no project");
    assert.ok(all.length > 0, "the board loaded no task");
    assert.strictEqual(summarize(loaded).open, all.filter((x) => x.status !== "done").length);
    const scoped = filterTasks(all, { owner: "all", project: "all", query: "" });
    let seen = 0;
    for (const status of STATUSES) {
      const rows = sortTasks(scoped, status);
      assert.strictEqual(rows.length, scoped.length);
      seen += rows.filter((x) => x.status === status).length;
    }
    assert.strictEqual(seen, all.length, "a task vanished between the tabs");
    const task = all.find((x) => x.title && !x.title.includes("`"));
    const view = Object.create(BoardView.prototype);
    view.expanded = new Set();
    const el = new FakeEl();
    view.taskRow(el, task, true);
    assert.ok(el.texts().join(" ").includes(task.title), "the row does not say " + task.title);
  });

  finish("plugin vault tests passed");
})().catch((err) => {
  console.error("FAIL " + (err && err.message ? err.message : err));
  process.exit(1);
});
