"use strict";

let obsidian;
try {
  obsidian = require("obsidian");
} catch (e) {
  obsidian = { Plugin: class {}, ItemView: class {}, PluginSettingTab: class {}, Setting: class {}, Notice: class {}, Modal: class {}, addIcon() {}, setIcon() {} };
}
const { Plugin, ItemView, PluginSettingTab, Setting, Modal, Notice, addIcon, setIcon } = obsidian;

const VIEW_TYPE = "medha-board";
const ICON_ID = "medha";
const ICON_SVG =
  '<g fill="none" stroke="currentColor" stroke-width="6" stroke-linecap="round" stroke-linejoin="round">' +
  '<path d="M24 24V78M24 24 50 50M76 24 50 50M76 24V78M50 50V68"/></g>' +
  '<circle cx="50" cy="76" r="7" fill="currentColor"/>';

const STATUSES = ["review", "in-progress", "backlog", "blocked", "done"];
const STATUS_LABEL = { review: "Review", "in-progress": "In progress", backlog: "Backlog", blocked: "Blocked", done: "Done" };
const PRIORITY_RANK = { high: 0, medium: 1, low: 2 };
const DEFAULTS = { root: "medha", userName: "", owner: "agent", tab: "review", project: "all", sortBy: "" };


function parseFrontmatter(lines) {
  const fm = {};
  if (lines[0] !== "---") return { fm, end: 0 };
  for (let i = 1; i < lines.length; i++) {
    if (lines[i] === "---") return { fm, end: i + 1 };
    const m = lines[i].match(/^(\w[\w-]*):\s*([^#]*?)\s*(?:#.*)?$/);
    if (m && m[2]) fm[m[1]] = m[2];
  }
  return { fm, end: 0 };
}

function parseRun(text) {
  const run = {};
  const s = text.match(/started (\d{4}-\d\d-\d\d(?: \d\d:\d\d)?)/);
  const e = text.match(/ended (\d{4}-\d\d-\d\d(?: \d\d:\d\d)?)/);
  const b = text.match(/branch (\S+)/);
  const a = text.match(/agent (\S+)/);
  const h = text.match(/(?:^|\s)harness(?::|\s+)([^:\s]+)/);
  if (s) run.started = s[1];
  if (e) run.ended = e[1];
  if (b) run.branch = b[1];
  if (a) run.agent = a[1];
  if (h) run.harness = h[1];
  return run;
}

function parseTrace(text) {
  const trace = { commits: [], pr: null };
  const c = text.match(/commits? ([0-9a-f, ]+?)(?: ·|$)/);
  if (c) trace.commits = c[1].split(/[,\s]+/).filter(Boolean);
  const pr = text.match(/\/pull\/(\d+)/i) || text.match(/\bPR \[?#(\d+)/i);
  if (pr) trace.pr = pr[1];
  return trace;
}

function parseProject(text, slug, path) {
  const lines = text.split(/\r?\n/);
  const { fm, end } = parseFrontmatter(lines);
  const project = { slug, path, name: fm.title || slug, status: fm.status || "active", repo: fm.repo || "", description: "", tasks: [] };
  const quote = lines.slice(end).find((l) => l.startsWith("> "));
  if (quote) project.description = quote.slice(2).trim();

  let cur = null;
  let field = null;
  const finish = () => {
    if (!cur) return;
    cur.title = (cur.fields.title || "").trim() || cur.slug;
    cur.description = (cur.fields.description || "").trim();
    cur.acceptance = (cur.fields.acceptance || "").trim();
    cur.note = (cur.fields.note || "").trim();
    cur.run = parseRun(cur.fields.run || "");
    const running = Boolean(cur.run.started) && !cur.run.ended;
    if (running && cur.status === "backlog") cur.openRun = true;
    else if (running && !STATUSES.includes(cur.status)) cur.status = "in-progress";
    else if (!STATUSES.includes(cur.status)) cur.status = "backlog";
    cur.trace = parseTrace(cur.fields.trace || "");
    delete cur.fields;
    project.tasks.push(cur);
    cur = null;
  };

  for (let i = end; i < lines.length; i++) {
    const line = lines[i];
    const head = line.match(/^- \[( |x|X)\] #task\b(.*)$/);
    if (head) {
      finish();
      cur = { project: slug, path, line: i, checked: head[1] !== " ", fields: {} };
      for (const m of head[2].matchAll(/([\w-]+)::(\S+)/g)) cur[m[1]] = m[2];
      cur.owner = cur.owner || "agent";
      cur.status = cur.status || "backlog";
      cur.priority = cur.priority || "medium";
      cur.type = cur.type || "";
      cur.slug = cur.slug || "task-" + i;
      field = null;
      continue;
    }
    if (!cur) continue;
    if (/^\S/.test(line)) { finish(); field = null; continue; }
    const f = line.match(/^\s+\*\*(\w+):\*\*\s*(.*)$/);
    if (f) {
      field = f[1].toLowerCase();
      cur.fields[field] = f[2];
    } else if (field && line.trim()) {
      cur.fields[field] += "\n" + line.trim();
    }
  }
  finish();
  return project;
}

function summarize(projects) {
  const byStatus = Object.fromEntries(STATUSES.map((s) => [s, 0]));
  const agents = new Set();
  let open = 0;
  for (const p of projects) {
    for (const t of p.tasks) {
      byStatus[t.status] = (byStatus[t.status] || 0) + 1;
      if (t.status !== "done") open++;
      if (t.status === "in-progress") {
        const label = t.run.harness || t.run.agent;
        if (label) agents.add(label);
      }
    }
  }
  return { projects: projects.filter((p) => p.status === "active").length, open, byStatus, agents: [...agents].sort() };
}

function filterTasks(tasks, f) {
  const q = (f.query || "").trim().toLowerCase();
  return tasks.filter(
    (t) =>
      (f.owner === "all" || t.owner === f.owner) &&
      (f.project === "all" || t.project === f.project) &&
      (!q || (t.title + " " + t.slug + " " + t.type).toLowerCase().includes(q))
  );
}
