"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");

const repo = path.join(__dirname, "..");
const plugin = require(path.join(repo, "plugin", "main.js"));

const vaultRoot = process.argv[2] || process.env.MEDHA_VAULT || path.join(repo, "examples", "demo");


const index = new Map();

function walkDisk(dir, rel) {
  const children = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    const childRel = rel + "/" + entry.name;
    let node;
    if (entry.isDirectory()) {
      node = { path: childRel, children: [] };
      index.set(childRel, node);
      node.children = walkDisk(full, childRel);
    } else if (entry.name.endsWith(".md")) {
      node = { path: childRel, diskPath: full };
      index.set(childRel, node);
    } else {
      continue;
    }
    children.push(node);
  }
  return children;
}

const root = { path: "medha", children: [] };
index.set("medha", root);
root.children = walkDisk(path.join(vaultRoot, "medha"), "medha");

const reads = [];
const fakeVault = {
  getAbstractFileByPath: (p) => index.get(p) || null,
  cachedRead: async (file) => {
    if (!file || typeof file === "string") {
      throw new Error("Cannot read properties of undefined (reading 'startsWith')");
    }
    reads.push(file.path);
    return fs.readFileSync(file.diskPath, "utf8");
  },
  read: async () => {
    throw new Error("vault.read() must not be needed when cachedRead exists");
  },
};

const instance = Object.create(plugin.prototype);
instance.settings = { root: "medha", project: "all", owner: "agent" };
instance.app = { vault: fakeVault };


(async () => {
  const projects = await plugin.prototype.loadProjects.call(instance);
  const unread = projects.failed.map((f) => f.slug + " (" + f.message.split("\n")[0] + ")");
  assert.ok(unread.length === 0, "could not read project " + unread.join(", "));
  assert.ok(projects.length > 0, "the vault has no project under medha/");
  assert.ok(reads.length === projects.length, "every project must be read once, as a TFile");
  for (const project of projects) {
    assert.ok(Array.isArray(project.tasks), project.slug + " has no tasks array");
    assert.ok(project.slug && project.name, project.slug + " has no name");
  }
  const total = projects.reduce((n, p) => n + p.tasks.length, 0);
  const stats = plugin.summarize(projects);
  assert.strictEqual(stats.projects, projects.length);
  assert.strictEqual(stats.open, projects.reduce((n, p) => n + p.tasks.filter((t) => t.status !== "done").length, 0));

  for (const project of projects) {
    for (const status of ["review", "in-progress", "backlog", "blocked", "done"]) {
      const rows = plugin.sortTasks(plugin.filterTasks(project.tasks, { owner: "all", project: "all", query: "" }), status);
      assert.ok(Array.isArray(rows));
    }
  }

  const line = projects.map((p) => `${p.slug}=${p.tasks.length}`).join(" ") + ` notes=${projects.reduce((n, p) => n + p.notes.length, 0)}`;
  console.log("ok   no project failed to load");
  console.log("ok   the board loads " + line + " (tasks " + total + ")");
  console.log("vault-e2e.js passed");
})().catch((err) => {
  console.error("FAIL " + err.message);
  process.exit(1);
});
