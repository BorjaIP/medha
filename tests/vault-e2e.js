// End-to-end check of the plugin's load path against a real vault.
//
// This is the test that would have caught 0.5.1: `vault.read()` takes a TFile, not a path
// string, and a fixture test that calls parseProject(text) skips the API that broke.
// It builds a fake vault mirroring Obsidian's contract (cachedRead rejects a string) and runs
// the plugin's own loadProjects over <vault>/medha.
//
// Usage: node tests/vault-e2e.js [vault]      # default: $MEDHA_VAULT or the repo's example
"use strict";
const assert = require("assert");
const fs = require("fs");
const path = require("path");

const repo = path.join(__dirname, "..");
const plugin = require(path.join(repo, "plugin", "main.js"));

const vaultRoot = process.argv[2] || process.env.MEDHA_VAULT || path.join(repo, "examples", "demo");

// ---------------------------------------------------------------- fake vault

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
      // Obsidian gives every TFile a stat; the notes card sorts on stat.mtime (newest first).
      node = { path: childRel, text: fs.readFileSync(full, "utf8"), stat: { mtime: fs.statSync(full).mtimeMs } };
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
    // Obsidian 1.14 dereferences file.path; a string throws exactly like the bug did.
    if (!file || typeof file === "string") {
      throw new Error("Cannot read properties of undefined (reading 'startsWith')");
    }
    reads.push(file.path);
    return file.text;
  },
  read: async () => {
    throw new Error("vault.read() must not be needed when cachedRead exists");
  },
};

const instance = Object.create(plugin.prototype);
instance.settings = { root: "medha", project: "all", owner: "agent" };
instance.app = { vault: fakeVault };

// ---------------------------------------------------------------- checks

(async () => {
  const projects = await plugin.prototype.loadProjects.call(instance);
  assert.ok(projects.length > 0, "the vault has no project under medha/");
  assert.ok(reads.length === projects.length, "every project must be read once, as a TFile");
  for (const project of projects) {
    assert.ok(Array.isArray(project.tasks), project.slug + " has no tasks array");
    assert.ok(project.slug && project.name, project.slug + " has no name");
  }
  // INV-02: the plugin names a project by its folder; the binary and the skills name it by
  // `project:`. They only agree while the two are equal, so a vault where they differ fails here.
  for (const project of projects) {
    const text = index.get(project.path).text.replace(/^﻿/, "");
    const fm = text.match(/^---\r?\n([\s\S]*?)\r?\n---/);
    const key = fm && fm[1].match(/^project:[ \t]*([^\s#]+)/m);
    assert.ok(key, project.path + " has no project: in its frontmatter");
    assert.strictEqual(project.slug, key[1], project.path + ": folder " + project.slug + " != project: " + key[1]);
  }

  // INV-01/03: only medha/<slug>/project.md is read, so logs/, loop.md, verify.md and sessions/
  // are never opened, and no project's notes include them.
  for (const r of reads) assert.match(r, /^medha\/[^/]+\/project\.md$/, "the loader opened " + r);
  for (const project of projects) {
    for (const note of project.notes) {
      assert.ok(note.path.startsWith("medha/" + project.slug + "/notes/"), note.path + " is not a note of " + project.slug);
      assert.ok(!/\/(logs|sessions)\/|\/(loop|verify)\.md$/.test(note.path), note.path + " is not a note");
    }
  }

  // INV-04: notes are newest first, and the loader sees the mtime the fake TFile carries.
  for (const project of projects) {
    const times = project.notes.map((r) => r.mtime || 0);
    assert.deepStrictEqual(times, times.slice().sort((a, b) => b - a), project.slug + ": notes are not newest first");
    for (const r of project.notes) assert.ok(r.mtime > 0, r.path + " has no mtime");
  }

  const total = projects.reduce((n, p) => n + p.tasks.length, 0);
  const stats = plugin.summarize(projects);
  assert.strictEqual(stats.projects, projects.length);
  assert.strictEqual(stats.open, projects.reduce((n, p) => n + p.tasks.filter((t) => t.status !== "done").length, 0));

  // The render filters and sorts must survive the real notes too.
  for (const project of projects) {
    for (const status of ["review", "in-progress", "backlog", "blocked", "done"]) {
      const rows = plugin.sortTasks(plugin.filterTasks(project.tasks, { owner: "all", project: "all", query: "" }), status);
      assert.ok(Array.isArray(rows));
    }
  }

  const line = projects.map((p) => `${p.slug}=${p.tasks.length}`).join(" ") + ` notes=${projects.reduce((n, p) => n + p.notes.length, 0)}`;
  console.log("ok   the board loads " + line + " (tasks " + total + ")");
  console.log("vault-e2e.js passed");
})().catch((err) => {
  console.error("FAIL " + err.message);
  process.exit(1);
});
