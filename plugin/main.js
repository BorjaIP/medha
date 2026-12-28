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
  const e = text.match(/ended (\d{4}-\d\d-\d\d(?: \d\d:\d\d)?)/) || text.match(/\bfinished (\d{4}-\d\d-\d\d(?: \d\d:\d\d)?)/);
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

const HASH = "(?:(?=[a-f]*\\d)[0-9a-f]{6,40}|[0-9a-f]{7,40})\\b";
const REVISION = HASH + "(?:\\.\\.\\.?" + HASH + ")?";
const COMMITS = new RegExp("\\b(?:commits?|merged as) +(" + REVISION + "(?:(?: *, *| +(?:and +)?)" + REVISION + ")*)", "gi");

function parseTrace(text) {
  const plain = text.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/`/g, "");
  const commits = [...plain.matchAll(COMMITS)].flatMap((m) => m[1].split(/[,\s]+/).filter((x) => x && x !== "and"));
  const prs = [...text.matchAll(/\/pull\/(\d+)|\bPR \[?#(\d+)/gi)].map((m) => m[1] || m[2]);
  const unique = [...new Set(prs)];
  const link = [...text.matchAll(/https?:\/\/[^\s)\]>]+\/pull\/(\d+)/g)].find((m) => m[1] === unique[0]);
  const trace = { commits: [...new Set(commits)], prs: unique, pr: unique[0] || null, url: link ? link[0] : null };
  const archived = text.match(/\[\[archived#([^\]|]+)(?:\|[^\]]*)?\]\]/);
  if (archived) trace.archived = archived[1].trim();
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
    cur.runText = cur.fields.run || "";
    cur.run = parseRun(cur.runText);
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
      if (field === "notes") field = "note";
      if (field === "note" && cur.fields.note) cur.fields.note += "\n" + f[2];
      else cur.fields[field] = f[2];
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
const SORTS = {
  priority: (a, b) => (PRIORITY_RANK[a.priority] ?? 1) - (PRIORITY_RANK[b.priority] ?? 1) || a.line - b.line,
  newest: (a, b) => b.line - a.line,
  oldest: (a, b) => a.line - b.line,
  activity: (a, b) => stampOf(b).localeCompare(stampOf(a)) || b.line - a.line,
  title: (a, b) => a.title.localeCompare(b.title),
};

const stampOf = (t) => t.run.ended || t.run.started || "";

function sortTasks(tasks, status, mode) {
  if (mode && SORTS[mode]) return tasks.slice().sort(SORTS[mode]);
  return tasks.slice().sort((a, b) => {
    if (status === "review" || status === "done") return stampOf(b).localeCompare(stampOf(a));
    return SORTS.priority(a, b);
  });
}

function toDate(s) {
  const m = s && s.match(/^(\d{4})-(\d\d)-(\d\d)(?: (\d\d):(\d\d))?$/);
  return m ? new Date(+m[1], +m[2] - 1, +m[3], +(m[4] || 0), +(m[5] || 0)) : null;
}

function ago(s, now) {
  const d = s instanceof Date ? s : toDate(s);
  if (!d) return "";
  const mins = Math.max(0, Math.round(((now || new Date()) - d) / 60000));
  if (mins < 60) return mins + "m ago";
  if (mins < 1440) return Math.round(mins / 60) + "h ago";
  return Math.round(mins / 1440) + "d ago";
}

function waiting(s, now) {
  const age = ago(s, now);
  return age ? "waiting " + age.replace(/ ago$/, "") : "";
}

const STALE_HOURS = 12;

function factText(t, now) {
  const out = { claim: "", stale: "", pr: "" };
  const started = t.status === "in-progress" && !t.run.ended && / \d\d:\d\d$/.test(t.run.started || "") ? toDate(t.run.started) : null;
  if (started) {
    const hours = Math.max(0, (now - started) / 3600000);
    out.claim = "claimed " + hours.toFixed(1) + "h";
    if (hours > STALE_HOURS) out.stale = "stale";
  }
  out.pr = t.trace.prs.map((n) => "#" + n).join(" ");
  return out;
}

function traceFacts({ commits, prs }) {
  const facts = [];
  if (commits.some((c) => c.includes(".."))) facts.push("commits " + commits.join(", "));
  else if (commits.length) facts.push(commits.length + " commits");
  if (prs.length) facts.push("PR " + prs.map((n) => "#" + n).join(", "));
  return facts;
}

function splitCode(text) {
  const parts = [];
  const re = /`([^`\n]+)`/g;
  let last = 0;
  let m;
  while ((m = re.exec(text))) {
    if (m.index > last) parts.push({ text: text.slice(last, m.index) });
    parts.push({ text: m[1], code: true });
    last = m.index + m[0].length;
  }
  if (last < text.length) parts.push({ text: text.slice(last) });
  return parts;
}

function richText(el, text) {
  for (const p of splitCode(text)) {
    if (p.code) el.createEl("code", { text: p.text });
    else el.appendText(p.text);
  }
}


function noteTitle(name) {
  const stem = String(name || "").replace(/\.md$/i, "").replace(/[-_]+/g, " ").trim();
  return stem ? stem.charAt(0).toUpperCase() + stem.slice(1) : "";
}

function noteRows(files, prefix) {
  const base = String(prefix || "").replace(/\/+$/, "") + "/";
  const rows = [];
  for (const f of files || []) {
    const p = typeof f === "string" ? f : f && f.path;
    if (typeof p !== "string" || !p.startsWith(base) || !/\.md$/i.test(p)) continue;
    const rel = p.slice(base.length);
    const cut = rel.lastIndexOf("/");
    const mtime = f && typeof f === "object" && f.stat && typeof f.stat.mtime === "number" ? f.stat.mtime : 0;
    const row = { path: p, title: noteTitle(rel.slice(cut + 1)), folder: cut < 0 ? "" : rel.slice(0, cut) };
    if (mtime) row.mtime = mtime;
    if (row.title) rows.push(row);
  }
  rows.sort((a, b) => (b.mtime || 0) - (a.mtime || 0) || a.folder.localeCompare(b.folder) || a.title.localeCompare(b.title));
  return rows;
}

function collapseList(list, rows, drawRow, limit) {
  let open = false;
  const draw = () => {
    list.empty();
    for (const r of open ? rows : rows.slice(0, limit)) drawRow(r);
    if (rows.length > limit) {
      const more = list.createDiv({ cls: "medha-more medha-more-btn", text: open ? "Show fewer" : "+" + (rows.length - limit) + " more" });
      more.onclick = () => { open = !open; draw(); };
    }
  };
  draw();
}

function hue(slug) {
  let h = 0;
  for (const c of slug) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}
const PRIORITIES = ["high", "medium", "low"];
const TYPES = ["feature", "fix", "research", "chore"];
const TAG_LIKE = /<\/?[A-Za-z][A-Za-z0-9._:-]*(?:\s[^<>`]*)?\/?>/g;

function safeText(text) {
  return text
    .split(/(`[^`]*`)/)
    .map((part, i) => (i % 2 ? part : part.replace(TAG_LIKE, (m) => "`" + m + "`")))
    .join("");
}

function slugify(title) {
  const words = title
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter(Boolean)
    .slice(0, 5);
  return words.join("-") || "task";
}

function uniqueSlug(base, taken) {
  let slug = base;
  for (let n = 2; taken.has(slug); n++) slug = base + "-" + n;
  return slug;
}

const oneLine = (text, max) => String(text || "").replace(/\s+/g, " ").trim().slice(0, max);

function buildTaskBlock(t) {
  const title = oneLine(t.title, 80);
  if (!title) throw new Error("A task needs a title");
  const priority = PRIORITIES.includes(t.priority) ? t.priority : "medium";
  const type = TYPES.includes(t.type) ? t.type : "chore";
  const lines = [
    "- [ ] #task owner::me status::backlog priority::" + priority + " type::" + type + " slug::" + t.slug,
    "  **Title:** " + safeText(title),
  ];
  const description = oneLine(t.description, 500);
  if (description) lines.push("  **Description:** " + safeText(description));
  return lines.join("\n");
}

function addTask(text, input) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const taken = new Set([...text.matchAll(/slug::(\S+)/g)].map((m) => m[1]));
  const slug = uniqueSlug(slugify(input.title), taken);
  const block = buildTaskBlock(Object.assign({}, input, { slug })).split("\n");
  const lines = text.split(/\r?\n/);
  const head = lines.findIndex((l) => /^## Tasks\s*$/.test(l));
  if (head < 0) {
    const body = text.replace(/\s+$/, "");
    return { slug, text: body + eol + eol + "## Tasks" + eol + eol + block.join(eol) + eol };
  }
  let end = lines.findIndex((l, i) => i > head && /^## /.test(l));
  if (end < 0) end = lines.length;
  let last = head;
  for (let i = head + 1; i < end; i++) if (lines[i].trim()) last = i;
  lines.splice(last + 1, 0, "", ...block);
  return { slug, text: lines.join(eol) };
}

function runCommand(t) {
  if (t.status === "backlog" || t.status === "in-progress") return "/medha-run task:" + t.slug + " project:" + t.project;
  return t.status === "review" ? "/medha-done " + t.slug + " project:" + t.project : "";
}

function removeTask(text, slug) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((l) => /^- \[( |x|X)\] #task\b/.test(l) && l.split(/\s+/).includes("slug::" + slug));
  if (start < 0) throw new Error("Task not found: " + slug);
  if (!lines[start].split(/\s+/).includes("owner::me")) throw new Error("Only your own tasks can be deleted");
  if (lines[start].split(/\s+/).includes("status::in-progress")) throw new Error("A task in progress cannot be deleted");
  let end = start + 1;
  while (end < lines.length && !/^\S/.test(lines[end])) end++;
  while (end - 1 > start && !lines[end - 1].trim()) end--;
  lines.splice(start, end - start);
  if (start > 0 && !lines[start - 1].trim() && (start >= lines.length || !lines[start].trim())) lines.splice(start, 1);
  return lines.join(eol);
}
class MedhaPlugin extends Plugin {
  async onload() {
    this.settings = Object.assign({}, DEFAULTS, await this.loadData());
    addIcon(ICON_ID, ICON_SVG);
    this.registerView(VIEW_TYPE, (leaf) => new BoardView(leaf, this));
    this.addRibbonIcon(ICON_ID, "Open Medha board", () => this.activate());
    this.addCommand({ id: "open-board", name: "Open board", callback: () => this.activate() });
    this.addSettingTab(new MedhaSettings(this.app, this));

    let timer = null;
    const touch = (file) => {
      const p = file && file.path;
      if (!p || !p.startsWith(this.settings.root + "/")) return;
      clearTimeout(timer);
      timer = setTimeout(() => this.refreshViews(), 400);
    };
    for (const ev of ["modify", "create", "delete", "rename"]) this.registerEvent(this.app.vault.on(ev, touch));
  }

  onunload() {
    this.app.workspace.detachLeavesOfType(VIEW_TYPE);
  }

  saveSettings() {
    return this.saveData(this.settings);
  }

  async activate() {
    let leaf = this.app.workspace.getLeavesOfType(VIEW_TYPE)[0];
    if (!leaf) {
      leaf = this.app.workspace.getLeaf("tab");
      await leaf.setViewState({ type: VIEW_TYPE, active: true });
    }
    this.app.workspace.revealLeaf(leaf);
  }

  refreshViews() {
    for (const leaf of this.app.workspace.getLeavesOfType(VIEW_TYPE)) leaf.view.refresh && leaf.view.refresh();
  }

  walk(dir, out = []) {
    const folder = this.app.vault.getAbstractFileByPath(dir);
    if (!folder || !folder.children) return out;
    for (const child of folder.children) {
      if (child.children) this.walk(child.path, out);
      else if (child.path.endsWith(".md")) out.push(child);
    }
    return out;
  }

  async readNote(file) {
    const vault = this.app.vault;
    if (vault.cachedRead) return vault.cachedRead(file);
    return vault.read(file);
  }

  async loadProjects() {
    const root = this.settings.root.replace(/\/+$/, "");
    const files = this.walk(root);
    const notes = files.filter((f) => /\/notes\/.+\.md$/.test(f.path));
    const projectFiles = files.filter((f) => new RegExp("^" + root.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "/[^/]+/project\\.md$").test(f.path));
    const projects = [];
    const failed = [];
    for (const file of projectFiles) {
      const filePath = file.path;
      const slug = filePath.split("/")[root.split("/").length];
      let project;
      try {
        project = parseProject(await this.readNote(file), slug, filePath);
      } catch (err) {
        console.error("Medha: cannot read " + filePath, err);
        failed.push({ slug, message: filePath + ": " + describeError(err) });
        continue;
      }
      project.notes = noteRows(notes, root + "/" + slug + "/notes");
      projects.push(project);
    }
    projects.sort((a, b) => a.name.localeCompare(b.name));
    return Object.assign(projects, { failed });
  }
}

function describeError(err) {
  if (!err) return "unknown error";
  const message = err.message || String(err);
  const where = (err.stack || "").split("\n").find((l) => /main\.js:/.test(l));
  return where ? message + "\n" + where.trim() : message;
}
class BoardView extends ItemView {
  constructor(leaf, plugin) {
    super(leaf);
    this.plugin = plugin;
    this.projects = [];
    this.expanded = new Set();
    this.query = "";
    this.error = "";
    this.failed = [];
  }
  getViewType() { return VIEW_TYPE; }
  getDisplayText() { return "Medha"; }
  getIcon() { return ICON_ID; }

  async onOpen() {
    this.contentEl.addClass("medha-root");
    await this.refresh();
  }

  set(key, value) {
    this.plugin.settings[key] = value;
    this.plugin.saveSettings();
    this.render();
  }

  render() {
    const el = this.contentEl;
    try {
      this.paint(el);
    } catch (err) {
      this.error = describeError(err);
      console.error("Medha: cannot render the board", err);
      el.empty();
      this.banner(el, this.error);
    }
  }

  paint(el) {
    const scroll = el.scrollTop;
    const focus = el.querySelector(".medha-search input:focus");
    const caret = focus ? focus.selectionStart : 0;
    el.empty();
    const s = this.plugin.settings;
    const now = new Date();
    const filters = { owner: s.owner, project: s.project, query: this.query };
    const all = this.projects.flatMap((p) => p.tasks);
    const tasks = filterTasks(all, filters);
    const scoped = this.projects.filter((p) => s.project === "all" || p.slug === s.project);
    const stats = summarize(scoped.map((p) => Object.assign({}, p, { tasks: filterTasks(p.tasks, { owner: s.owner, project: "all", query: "" }) })));

    const page = el.createDiv({ cls: "medha-page" });
    if (this.error) this.banner(page, this.error, this.failed);
    this.header(page, now);
    this.statCards(page, stats);
    const grid = page.createDiv({ cls: "medha-grid" });
    const main = grid.createDiv({ cls: "medha-main" });
    const side = grid.createDiv({ cls: "medha-side" });
    this.taskCard(main, tasks);
    this.progressCard(main);
    this.nightCard(side, now);
    this.reviewCard(side, filterTasks(all, { owner: "all", project: s.project, query: "" }));
    this.notesCard(side, this.projects.find((p) => p.slug === s.project));
    this.activityCard(side, filterTasks(all, { owner: "all", project: s.project, query: "" }), now);

    el.scrollTop = scroll;
    if (focus) {
      const input = el.querySelector(".medha-search input");
      input.focus();
      input.setSelectionRange(caret, caret);
    }
  }

  header(parent, now) {
    const s = this.plugin.settings;
    const h = parent.createDiv({ cls: "medha-header" });
    const left = h.createDiv({ cls: "medha-header-left" });
    const hour = now.getHours();
    const greet = hour < 12 ? "Good morning" : hour < 20 ? "Good afternoon" : "Good evening";
    left.createEl("h1", { text: s.userName ? greet + ", " + s.userName : greet });
    const date = now.toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long" });
    left.createDiv({ cls: "medha-sub", text: date + " · here is what is happening across your Medha projects" });

    const right = h.createDiv({ cls: "medha-controls" });
    const sel = right.createEl("select", { cls: "dropdown medha-select" });
    sel.createEl("option", { value: "all", text: "All projects" });
    for (const p of this.projects) sel.createEl("option", { value: p.slug, text: p.name });
    sel.value = s.project;
    sel.onchange = () => this.set("project", sel.value);

    const seg = right.createDiv({ cls: "medha-seg" });
    for (const [v, label] of [["agent", "Agent"], ["me", "Me"], ["all", "All"]]) {
      const b = seg.createEl("button", { text: label, cls: s.owner === v ? "is-on" : "" });
      b.onclick = () => this.set("owner", v);
    }
    const search = right.createDiv({ cls: "medha-search" });
    setIcon(search.createSpan({ cls: "medha-search-icon" }), "search");
    const input = search.createEl("input", { type: "search", placeholder: "Search tasks…" });
    input.value = this.query;
    input.oninput = () => { this.query = input.value; this.render(); };
    const add = right.createEl("button", { cls: "mod-cta medha-add" });
    setIcon(add.createSpan(), "plus");
    add.createSpan({ text: "Add task" });
    add.onclick = () => this.addTask();
    const refresh = right.createEl("button", { cls: "medha-icon-btn", attr: { "aria-label": "Refresh" } });
    setIcon(refresh, "refresh-cw");
    refresh.onclick = () => this.refresh();
  }

  addTask() {
    if (!this.projects.length) {
      new Notice("No Medha project found under “" + this.plugin.settings.root + "/”.");
      return;
    }
    const current = this.plugin.settings.project;
    const start = this.projects.find((p) => p.slug === current) || this.projects.find((p) => p.status === "active") || this.projects[0];
    new AddTaskModal(this.app, this.projects, start.slug, async (input) => {
      const file = this.app.vault.getAbstractFileByPath(input.project.path);
      if (!file) throw new Error("Project note not found: " + input.project.path);
      let slug = "";
      await this.app.vault.process(file, (data) => {
        const r = addTask(data, input);
        slug = r.slug;
        return r.text;
      });
      Object.assign(this.plugin.settings, { owner: "me", tab: "backlog", project: input.project.slug });
      await this.plugin.saveSettings();
      new Notice("Task added: " + slug);
      await this.refresh();
    }).open();
  }

  deleteTask(t) {
    new ConfirmDeleteModal(this.app, t.title, async () => {
      const file = this.app.vault.getAbstractFileByPath(t.path);
      if (!file) throw new Error("Project note not found: " + t.path);
      await this.app.vault.process(file, (data) => removeTask(data, t.slug));
      this.expanded.delete(t.path + "#" + t.slug);
      new Notice("Task deleted: " + t.slug);
      await this.refresh();
    }).open();
  }

  statCards(parent, stats) {
    const row = parent.createDiv({ cls: "medha-stats" });
    const card = (label, value, sub, tone, icon) => {
      const c = row.createDiv({ cls: "medha-stat" });
      const l = c.createDiv({ cls: "medha-stat-label" });
      setIcon(l.createSpan(), icon);
      l.createSpan({ text: label });
      c.createDiv({ cls: "medha-stat-value " + (tone || ""), text: String(value) });
      c.createDiv({ cls: "medha-stat-sub " + (tone || ""), text: sub });
    };
    const b = stats.byStatus;
    const running = stats.agents.length ? " · " + stats.agents.join(", ") : "";
    const activeProjects = this.projects.filter((p) => p.status === "active").length;
    card("Active projects", activeProjects, this.projects.length - activeProjects + " paused", "", "folder-kanban");
    card("Open tasks", stats.open, b["in-progress"] + " in progress" + running, "", "circle-dashed");
    card("In review", b.review, "waiting for you", b.review ? "is-warn" : "", "eye");
    card("Blocked", b.blocked, b.blocked ? "need attention" : "all clear", b.blocked ? "is-bad" : "is-good", "octagon-alert");
  }

  taskCard(parent, tasks) {
    const s = this.plugin.settings;
    const card = parent.createDiv({ cls: "medha-card" });
    const head = card.createDiv({ cls: "medha-card-head" });
    head.createEl("h2", { text: s.owner === "all" ? "Tasks" : s.owner === "me" ? "My tasks" : "Agent tasks" });
    const tabs = head.createDiv({ cls: "medha-tabs" });
    for (const st of STATUSES) {
      const n = tasks.filter((t) => t.status === st).length;
      const b = tabs.createEl("button", { cls: s.tab === st ? "is-on" : "" });
      b.createSpan({ text: STATUS_LABEL[st] });
      b.createSpan({ cls: "medha-count", text: String(n) });
      b.onclick = () => this.set("tab", st);
    }
    const sort = head.createEl("select", { cls: "medha-sort", attr: { "aria-label": "Sort tasks" } });
    for (const [value, label] of [["", "Sort: default"], ["priority", "Priority"], ["newest", "Newest"], ["oldest", "Oldest"], ["activity", "Last activity"], ["title", "Title"]]) {
      sort.createEl("option", { value, text: label });
    }
    sort.value = s.sortBy || "";
    sort.onchange = () => this.set("sortBy", sort.value);
    const list = card.createDiv({ cls: "medha-list" });
    const rows = sortTasks(tasks.filter((t) => t.status === s.tab), s.tab, s.sortBy);
    if (!rows.length) list.createDiv({ cls: "medha-empty", text: "Nothing in " + STATUS_LABEL[s.tab].toLowerCase() + "." });
    for (const t of rows) this.taskRow(list, t, true);
  }

  taskRow(parent, t, showProject) {
    const key = t.path + "#" + t.slug;
    const row = parent.createDiv({ cls: "medha-row" + (this.expanded.has(key) ? " is-open" : "") });
    const line = row.createDiv({ cls: "medha-row-line" });
    const said = factText(t, new Date());
    line.createSpan({ cls: "medha-status is-" + t.status });
    if (said.stale) line.createSpan({ cls: "medha-chip is-warn", text: said.stale });
    richText(line.createSpan({ cls: "medha-title" }), t.title);
    if (t.type) line.createSpan({ cls: "medha-chip", text: t.type });
    if (t.owner === "me") line.createSpan({ cls: "medha-chip is-me", text: "me" });
    if (t.status === "in-progress" && t.run.agent) line.createSpan({ cls: "medha-chip is-agent", text: t.run.agent });
    if (t.status === "in-progress") {
      if (t.run.harness) line.createSpan({ cls: "medha-chip is-agent", text: t.run.harness });
      else if (!t.run.started || t.run.ended) line.createSpan({ cls: "medha-chip is-warn", text: "no run" });
    }
    if (t.openRun) line.createSpan({ cls: "medha-chip is-warn", text: "open run" });
    if (said.claim) line.createSpan({ cls: "medha-chip", text: said.claim });
    const meta = line.createDiv({ cls: "medha-meta" });
    if (showProject) {
      const p = meta.createSpan({ cls: "medha-proj" });
      p.createSpan({ cls: "medha-dot", attr: { style: "background:hsl(" + hue(t.project) + " 60% 55%)" } });
      p.createSpan({ text: t.project });
    }
    const bars = meta.createSpan({ cls: "medha-prio", attr: { "aria-label": t.priority } });
    const lvl = { high: 3, medium: 2, low: 1 }[t.priority] || 2;
    for (let i = 1; i <= 3; i++) bars.createSpan({ cls: i <= lvl ? "on" : "" });
    const when = t.status === "review" ? waiting(t.run.ended || t.run.started, new Date()) : ago(t.run.ended || t.run.started, new Date());
    meta.createSpan({ cls: "medha-when", text: when || "—" });
    line.onclick = () => {
      this.expanded.has(key) ? this.expanded.delete(key) : this.expanded.add(key);
      row.toggleClass("is-open", this.expanded.has(key));
    };

    if (said.pr) row.createDiv({ cls: "medha-pr", text: said.pr });
    const d = row.createDiv({ cls: "medha-detail" });
    const field = (label, text) => {
      if (!text) return;
      const f = d.createDiv({ cls: "medha-field" });
      f.createDiv({ cls: "medha-field-label", text: label });
      richText(f.createDiv({ cls: "medha-field-text" }), text);
    };
    field("Description", t.description);
    field("Acceptance", t.acceptance);
    field("Note", t.note);
    const command = runCommand(t);
    if (command) {
      const f = d.createDiv({ cls: "medha-field" });
      f.createDiv({ cls: "medha-field-label", text: "Command" });
      const cmd = f.createDiv({ cls: "medha-cmd-row" });
      const input = cmd.createEl("input", { cls: "medha-cmd", attr: { type: "text", readonly: "" } });
      input.value = command;
      input.onfocus = () => input.select();
      const copy = cmd.createEl("button", { text: "Copy" });
      copy.onclick = async (e) => {
        e.stopPropagation();
        await navigator.clipboard.writeText(command);
        new Notice("Command copied");
      };
    }
    const facts = [];
    if (t.run.branch) facts.push("branch " + t.run.branch);
    if (t.run.harness) facts.push("harness " + t.run.harness);
    if (t.run.started) facts.push("started " + t.run.started);
    if (t.run.ended) facts.push("ended " + t.run.ended);
    facts.push(...traceFacts(t.trace));
    if (facts.length) d.createDiv({ cls: "medha-facts", text: facts.join(" · ") });
    const actions = d.createDiv({ cls: "medha-task-actions" });
    const open = actions.createEl("button", { cls: "medha-open", text: "Open in note" });
    open.onclick = async (e) => {
      e.stopPropagation();
      const file = this.app.vault.getAbstractFileByPath(t.path);
      if (file) await this.app.workspace.getLeaf("tab").openFile(file, { eState: { line: t.line } });
    };
    this.archivedAction(actions, t);
    if (t.owner === "me" && t.status !== "in-progress") {
      const del = actions.createEl("button", { cls: "medha-delete", text: "Delete task" });
      del.onclick = (e) => {
        e.stopPropagation();
        this.deleteTask(t);
      };
    }
  }
}
Object.assign(BoardView.prototype, {
  progressCard(parent) {
    const s = this.plugin.settings;
    const card = parent.createDiv({ cls: "medha-card" });
    const head = card.createDiv({ cls: "medha-card-head" });
    head.createEl("h2", { text: "Project progress" });
    if (s.project !== "all") {
      const b = head.createEl("button", { cls: "medha-link", text: "All projects" });
      b.onclick = () => this.set("project", "all");
    }
    const table = card.createDiv({ cls: "medha-table" });
    const hd = table.createDiv({ cls: "medha-tr is-head" });
    for (const c of ["Project", "Status", "Progress", "Review", "Open"]) hd.createDiv({ text: c });
    for (const p of this.projects) {
      const done = p.tasks.filter((t) => t.status === "done").length;
      const pct = p.tasks.length ? Math.round((100 * done) / p.tasks.length) : 0;
      const tr = table.createDiv({ cls: "medha-tr is-click" + (s.project === p.slug ? " is-on" : "") });
      const name = tr.createDiv({ cls: "medha-td-name" });
      name.createSpan({ cls: "medha-dot", attr: { style: "background:hsl(" + hue(p.slug) + " 60% 55%)" } });
      name.createSpan({ text: p.name });
      tr.createDiv().createSpan({ cls: "medha-pill", text: p.status });
      const bar = tr.createDiv({ cls: "medha-bar-cell" });
      bar.createDiv({ cls: "medha-bar" }).createDiv({ cls: "medha-bar-fill", attr: { style: "width:" + pct + "%" } });
      bar.createSpan({ text: pct + "%" });
      tr.createDiv({ text: String(p.tasks.filter((t) => t.status === "review").length) });
      tr.createDiv({ text: String(p.tasks.filter((t) => t.status !== "done").length) });
      tr.onclick = () => this.set("project", s.project === p.slug ? "all" : p.slug);
    }
    if (!this.projects.length) table.createDiv({ cls: "medha-empty", text: "No project.md found under “" + s.root + "/”." });
  },
  reviewCard(parent, tasks) {
    const card = parent.createDiv({ cls: "medha-card" });
    const head = card.createDiv({ cls: "medha-card-head" });
    head.createEl("h2", { text: "Waiting on you" });
    const rows = sortTasks(tasks.filter((t) => t.status === "review"), "review");
    const tabs = card.createDiv({ cls: "medha-tabs medha-wait-tabs" });
    const list = card.createDiv({ cls: paneClass(this, "rows") });
    if (!rows.length) list.createDiv({ cls: "medha-empty", text: "Nothing to review." });
    else collapseList(list, rows, (t) => {
      const r = list.createDiv({ cls: "medha-side-row" });
      r.createSpan({ cls: "medha-dot", attr: { style: "background:hsl(" + hue(t.project) + " 60% 55%)" } });
      richText(r.createSpan({ cls: "medha-side-title" }), t.title);
      r.createSpan({ cls: "medha-when", text: waiting(t.run.ended || t.run.started, new Date()) || "—" });
      r.onclick = () => this.openAt(t.path, t.line);
    }, 8);
    this.waitingTabs(card, { head, tabs, list }, rows);
  },
  notesCard(parent, project) {
    if (!project) return;
    const rows = project.notes || [];
    const card = parent.createDiv({ cls: "medha-card" });
    const head = card.createDiv({ cls: "medha-card-head" });
    head.createEl("h2", { text: "Project notes" });
    head.createSpan({ cls: "medha-count", text: String(rows.length) });
    const list = card.createDiv({ cls: "medha-side-list" });
    if (!rows.length) {
      list.createDiv({ cls: "medha-empty", text: "No notes yet. A run writes them under notes/." });
      return;
    }
    collapseList(list, rows, (r) => {
      const row = list.createDiv({ cls: "medha-side-row" });
      const icon = row.createSpan({ cls: "medha-note-icon" });
      setIcon(icon, "file-text");
      row.createSpan({ cls: "medha-side-title", text: r.title });
      if (r.folder) row.createSpan({ cls: "medha-chip", text: r.folder });
      row.onclick = async () => {
        const file = this.app.vault.getAbstractFileByPath(r.path);
        if (file) await this.app.workspace.getLeaf("tab").openFile(file);
      };
    }, 6);
  },
  activityCard(parent, tasks, now) {
    const card = parent.createDiv({ cls: "medha-card" });
    card.createDiv({ cls: "medha-card-head" }).createEl("h2", { text: "Recent activity" });
    const events = [];
    for (const t of tasks) {
      if (t.run.ended) events.push({ at: t.run.ended, verb: "finished", t });
      else if (t.run.started) events.push({ at: t.run.started, verb: "started", t });
    }
    events.sort((a, b) => b.at.localeCompare(a.at));
    const list = card.createDiv({ cls: "medha-side-list" });
    if (!events.length) list.createDiv({ cls: "medha-empty", text: "No runs recorded yet." });
    for (const e of events.slice(0, 6)) {
      const r = list.createDiv({ cls: "medha-side-row is-activity" });
      const text = r.createDiv({ cls: "medha-side-title" });
      text.createSpan({ cls: "medha-verb", text: "Agent " + e.verb + " " });
      richText(text.createSpan(), e.t.title);
      r.createSpan({ cls: "medha-when", text: ago(e.at, now) });
    }
  }
});
Object.assign(BoardView.prototype, {
  async refresh() {
    try {
      this.projects = await this.plugin.loadProjects();
      this.failed = this.projects.failed;
      this.error = this.failed.map((f) => f.message).join("\n");
    } catch (err) {
      this.failed = [];
      this.error = describeError(err);
      console.error("Medha: cannot read the board", err);
    }
    this.state = {};
    try {
      for (const p of this.projects) this.state[p.slug] = await this.plugin.loadState(p);
    } catch (err) {
      console.error("Medha: cannot read the night files", err);
    }
    this.render();
  },
  banner(parent, message, failed) {
    const missing = (failed || []).map((f) => f.slug);
    const card = parent.createDiv({ cls: "medha-card medha-error" });
    card.createEl("h2", { text: missing.length ? "Some projects could not be read" : "The board could not be read" });
    if (missing.length) card.createDiv({ text: "Missing from the board: " + missing.join(", ") });
    card.createEl("pre", { cls: "medha-error-text", text: message });
    const hint = missing.length
      ? "Every other project is shown. Check the file above, or copy this text into an issue."
      : "The vault is fine: this is the plugin. Copy this text into an issue.";
    card.createDiv({ cls: "medha-empty", text: hint });
    const retry = card.createEl("button", { text: "Try again", cls: "mod-cta" });
    retry.onclick = () => this.refresh();
  }
});
Object.assign(BoardView.prototype, {
  archivedAction(actions, t) {
    const heading = t.trace.archived;
    if (!heading) return;
    const button = actions.createEl("button", { cls: "medha-open", text: "Open archived block" });
    button.onclick = async (e) => {
      e.stopPropagation();
      const note = t.path.replace(/project\.md$/, "archived");
      if (!this.app.vault.getAbstractFileByPath(note + ".md")) {
        new Notice("Archive not found: " + note + ".md");
        return;
      }
      await this.app.workspace.openLinkText(note + "#" + heading, t.path, "tab");
    };
  }
});
class AddTaskModal extends Modal {
  constructor(app, projects, startSlug, onSubmit) {
    super(app);
    this.projects = projects;
    this.onSubmit = onSubmit;
    this.values = { title: "", description: "", project: startSlug, priority: "medium", type: "chore" };
  }

  onOpen() {
    const { contentEl } = this;
    contentEl.addClass("medha-modal");
    contentEl.createEl("h2", { text: "Add a task for yourself" });
    contentEl.createDiv({ cls: "medha-modal-hint", text: "It is written to the project note as your own backlog task. No AI involved." });

    new Setting(contentEl).setName("Title").addText((t) => {
      t.setPlaceholder("What do you need to do?").onChange((v) => (this.values.title = v));
      t.inputEl.maxLength = 80;
      t.inputEl.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); this.submit(); } });
      setTimeout(() => t.inputEl.focus(), 0);
    });
    new Setting(contentEl).setName("Description").setDesc("Optional.").addTextArea((t) => {
      t.onChange((v) => (this.values.description = v));
      t.inputEl.rows = 3;
    });
    new Setting(contentEl).setName("Project").addDropdown((d) => {
      for (const p of this.projects) d.addOption(p.slug, p.name);
      d.setValue(this.values.project).onChange((v) => (this.values.project = v));
    });
    new Setting(contentEl).setName("Priority").addDropdown((d) => {
      for (const v of PRIORITIES) d.addOption(v, v);
      d.setValue(this.values.priority).onChange((v) => (this.values.priority = v));
    });
    new Setting(contentEl).setName("Type").addDropdown((d) => {
      for (const v of TYPES) d.addOption(v, v);
      d.setValue(this.values.type).onChange((v) => (this.values.type = v));
    });

    this.error = contentEl.createDiv({ cls: "medha-modal-error" });
    const row = contentEl.createDiv({ cls: "modal-button-container" });
    const ok = row.createEl("button", { cls: "mod-cta", text: "Add task" });
    ok.onclick = () => this.submit();
    row.createEl("button", { text: "Cancel" }).onclick = () => this.close();
  }

  async submit() {
    const title = this.values.title.trim();
    if (!title) {
      this.error.setText("Write a title first.");
      return;
    }
    const project = this.projects.find((p) => p.slug === this.values.project);
    try {
      await this.onSubmit(Object.assign({}, this.values, { title, project }));
      this.close();
    } catch (e) {
      this.error.setText(String(e && e.message ? e.message : e));
    }
  }

  onClose() {
    this.contentEl.empty();
  }
}

class ConfirmDeleteModal extends Modal {
  constructor(app, title, onConfirm) {
    super(app);
    this.title = title;
    this.onConfirm = onConfirm;
  }

  onOpen() {
    const { contentEl } = this;
    contentEl.addClass("medha-modal");
    contentEl.createEl("h2", { text: "Delete this task?" });
    richText(contentEl.createDiv({ cls: "medha-modal-hint" }), this.title);
    contentEl.createDiv({ cls: "medha-modal-hint", text: "It is removed from the project note. This cannot be undone from the board." });
    this.error = contentEl.createDiv({ cls: "medha-modal-error" });
    const row = contentEl.createDiv({ cls: "modal-button-container" });
    const ok = row.createEl("button", { cls: "mod-warning", text: "Delete" });
    ok.onclick = async () => {
      try {
        await this.onConfirm();
        this.close();
      } catch (e) {
        this.error.setText(String(e && e.message ? e.message : e));
      }
    };
    row.createEl("button", { text: "Cancel" }).onclick = () => this.close();
  }

  onClose() {
    this.contentEl.empty();
  }
}


class MedhaSettings extends PluginSettingTab {
  constructor(app, plugin) {
    super(app, plugin);
    this.plugin = plugin;
  }
  display() {
    const { containerEl } = this;
    containerEl.empty();
    new Setting(containerEl)
      .setName("Medha folder")
      .setDesc("Vault folder that holds one subfolder per project, each with a project.md.")
      .addText((t) => t.setValue(this.plugin.settings.root).onChange(async (v) => {
        this.plugin.settings.root = v.trim() || DEFAULTS.root;
        await this.plugin.saveSettings();
        this.plugin.refreshViews();
      }));
    new Setting(containerEl)
      .setName("Your name")
      .setDesc("Used in the greeting. Optional.")
      .addText((t) => t.setValue(this.plugin.settings.userName).onChange(async (v) => {
        this.plugin.settings.userName = v.trim();
        await this.plugin.saveSettings();
        this.plugin.refreshViews();
      }));
  }
}

module.exports = MedhaPlugin;
Object.assign(module.exports, { default: MedhaPlugin, BoardView, parseProject, summarize, filterTasks, sortTasks, ago, waiting, splitCode, slugify, uniqueSlug, safeText, buildTaskBlock, addTask, removeTask, runCommand, noteTitle, noteRows, describeError });
const ROUND_END = /^\*\*Round-end:\*\*\s*(\d+)\s*·\s*ended\s+([^·]+?)\s*·\s*kpi\s+([^·]+?)\s*·\s*delta\s+(.+?)\s*$/;
const DAY_NAMES = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const OUTCOME_WORDS = /(?<![A-Za-z0-9_])outcome\s+(passed|ci|failed|budget-stop|aborted)(?![A-Za-z0-9_])/;

function parseLoopLog(text) {
  const rounds = [];
  for (const line of String(text || "").split(/\r?\n/)) {
    const m = line.match(ROUND_END);
    if (m) rounds.push({ round: Number(m[1]), ended: m[2], kpi: m[3], delta: m[4] });
  }
  return rounds;
}

function digestSections(text) {
  const sections = {};
  let name = "";
  for (const line of String(text || "").split(/\r?\n/)) {
    const head = line.match(/^##\s+(.+?)\s*$/);
    if (head) name = head[1].toLowerCase();
    else if (name) (sections[name] = sections[name] || []).push(line);
  }
  return sections;
}

function tableRows(lines) {
  const rows = (lines || []).filter((l) => l.trim().startsWith("|")).map((l) =>
    l.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((c) => c.replace(/\\\|/g, "|").trim()));
  return rows.slice(1).filter((r) => !r.every((c) => /^:?-+:?$/.test(c)));
}

function bullets(lines) {
  return (lines || []).map((l) => l.match(/^\s*[-*]\s+(.*\S)\s*$/)).filter(Boolean).map((m) => m[1].replace(/\\\|/g, "|"))
    .filter((w) => !/^nothing waits on you$/i.test(w));
}

function parseDigest(text, name) {
  const body = String(text || "");
  const sections = digestSections(body);
  const dated = (name || "").match(/\d{4}-\d\d-\d\d/) || body.match(/^(?:# Night digest |End: )(\d{4}-\d\d-\d\d)/m);
  const digest = { date: dated ? dated[1] || dated[0] : "", attempts: null, tasks: [], waits: [] };
  if (sections.attempts) {
    digest.tasks = tableRows(sections.attempts).map((r) => ({ slug: r[0], verdict: r[1] || "", pr: r[4] && r[4] !== "-" ? r[4] : "" }));
    digest.attempts = digest.tasks.length;
    digest.waits = bullets(sections["needs you"]);
    return digest;
  }
  const count = body.match(/^- attempts:\s*(\d+)\s*$/m);
  digest.tasks = tableRows(sections.tasks).map((r) => ({ slug: r[0], verdict: r[1] || "", pr: r[2] && r[2] !== "-" ? r[2] : "" }));
  digest.attempts = count ? Number(count[1]) : null;
  digest.waits = bullets(sections["what waits on you"]);
  return digest;
}

function parseWindow(value) {
  const clock = (s) => (/^([01]\d|2[0-3]):([0-5]\d)$/.test(s) ? Number(s.slice(0, 2)) * 60 + Number(s.slice(3)) : null);
  const [from, to] = String(value).split("-");
  const start = clock(from);
  const end = clock(to);
  if (start === null || end === null || String(value).split("-").length !== 2) throw new Error('night: expected HH:MM-HH:MM, got "' + value + '"');
  if (start === end) throw new Error('night: "' + value + '" opens and closes at the same minute');
  return { start, end };
}

function parseDays(value) {
  const bad = () => new Error('night-days: expected a comma list or a range of mon..sun, got "' + value + '"');
  const day = (s) => {
    const at = DAY_NAMES.indexOf(s.trim());
    if (at < 0) throw bad();
    return at;
  };
  const days = new Set();
  for (const item of String(value).split(",")) {
    const [from, to] = item.includes("-") ? item.split(/-(.*)/s).slice(0, 2).map(day) : [day(item), day(item)];
    for (let at = from; ; at = (at + 1) % 7) {
      days.add(at);
      if (at === to) break;
    }
  }
  return days;
}

function parseNight(fm) {
  return { window: fm.night ? parseWindow(fm.night) : null, days: fm["night-days"] ? parseDays(fm["night-days"]) : null };
}

function nextOpening(night, now) {
  if (!night.window) return null;
  const pad = (n) => String(n).padStart(2, "0");
  for (let ahead = 0; ahead <= 7; ahead++) {
    const at = new Date(now.getFullYear(), now.getMonth(), now.getDate() + ahead, Math.floor(night.window.start / 60), night.window.start % 60);
    if (at > now && (!night.days || night.days.has((at.getDay() + 6) % 7))) {
      return at.getFullYear() + "-" + pad(at.getMonth() + 1) + "-" + pad(at.getDate()) + " " + pad(at.getHours()) + ":" + pad(at.getMinutes());
    }
  }
  return null;
}

function outcomeOf(t) {
  for (const text of [t.runText, t.note]) {
    const m = String(text || "").match(OUTCOME_WORDS);
    if (m) return m[1];
  }
  return null;
}

function readyRows(project) {
  const satisfied = (slug) => project.tasks.some((o) => o.slug === slug && (o.status === "done" || (o.status === "review" && outcomeOf(o) === "passed")));
  const waitingOn = (t) => String(t.blocked_by || "").split(",").filter(Boolean).some((entry) =>
    entry.startsWith("external:") ? entry.slice(9).trim() : !satisfied(entry));
  return project.tasks.filter((t) => t.status === "backlog" && t.owner === "agent" && !waitingOn(t));
}

function safeCard(view, parent, title, draw) {
  const card = parent.createDiv({ cls: "medha-card" });
  try {
    draw.call(view, card);
  } catch (err) {
    console.error("Medha: cannot draw " + title, err);
    card.empty();
    card.toggleClass("medha-error", true);
    card.createDiv({ cls: "medha-empty", text: title + " could not be drawn: " + describeError(err) });
  }
  return card;
}

Object.assign(module.exports, { parseLoopLog, parseDigest, parseNight, nextOpening, readyRows, safeCard });
async function attempt(read) {
  try {
    return await read();
  } catch (err) {
    console.error("Medha: cannot read a night file", err);
    return { error: describeError(err) };
  }
}

Object.assign(MedhaPlugin.prototype, {
  async loadState(project) {
    const vault = this.app.vault;
    const adapter = vault.adapter;
    const dir = project.path.replace(/\/project\.md$/, "");
    const dot = (read) => (adapter ? attempt(read) : { unavailable: true });
    const dotText = async (name) => {
      const at = dir + "/.medha/" + name;
      return (await adapter.exists(at)) ? { text: await adapter.read(at) } : null;
    };
    const state = {};
    state.loop = await attempt(async () => {
      const file = vault.getAbstractFileByPath(dir + "/loop.md");
      if (!file) return null;
      const text = await this.readNote(file);
      return { text, fm: parseFrontmatter(text.split(/\r?\n/)).fm };
    });
    state.log = await dot(() => dotText("loop-log.md"));
    state.lock = await dot(() => dotText("run.lock"));
    state.night = await dot(async () => {
      if (!(await adapter.exists(dir + "/.medha/night"))) return null;
      const { files } = await adapter.list(dir + "/.medha/night");
      return { names: files.map((f) => f.split("/").pop()).filter((n) => /^digest-.*\.md$/.test(n)).sort() };
    });
    state.digest = await attempt(async () => {
      const [native] = (project.notes || []).filter((r) => !r.folder && /\/run-[^/]*\.md$/.test(r.path))
        .sort((a, b) => (b.mtime || 0) - (a.mtime || 0) || b.path.localeCompare(a.path));
      const file = native && vault.getAbstractFileByPath(native.path);
      if (file) return { name: native.path.split("/").pop(), path: native.path, text: await this.readNote(file), native: true };
      if (!state.night || state.night.error || state.night.unavailable) return state.night;
      const name = state.night.names[state.night.names.length - 1];
      return name ? { name, text: (await dotText("night/" + name)).text, native: false } : null;
    });
    return state;
  }
});
Object.assign(BoardView.prototype, {
  nightCard(parent, now) {
    const s = this.plugin.settings;
    const declares = (p) => (((this.state || {})[p.slug] || {}).loop || {}).fm?.night;
    for (const p of this.projects) {
      if (s.project === "all" ? declares(p) : p.slug === s.project) {
        safeCard(this, parent, "Night · " + p.name, (card) => this.nightBody(card, p, now));
      }
    }
  },
  nightBody(card, project, now) {
    const state = (this.state || {})[project.slug] || {};
    card.createDiv({ cls: "medha-card-head" }).createEl("h2", { text: "Night · " + project.name });
    const body = card.createDiv({ cls: "medha-night" });
    const say = (text, cls) => body.createDiv({ cls: "medha-night-row" + (cls ? " " + cls : ""), text });
    const failed = (what, part) => say(what + " could not be read: " + part.error, "is-warn");
    const night = parseNight((state.loop && state.loop.fm) || {});
    say(night.window ? "next " + (nextOpening(night, now) || "none") : "no night window declared");
    if (!("lock" in state) || (state.lock && state.lock.unavailable)) {
      say("Night files cannot be read in this vault.", "is-empty");
      return;
    }
    if (!state.night && !state.digest) {
      say("The loop has never run here.", "is-empty");
      return;
    }
    const lock = state.lock;
    if (lock && lock.error) failed("lease", lock);
    else say("lease " + (lock ? "held by " + (lock.text.split(/\r?\n/)[0].trim() || "unknown") : "none"));
    const rounds = state.log && state.log.text ? parseLoopLog(state.log.text) : [];
    const last = rounds[rounds.length - 1];
    if (state.log && state.log.error) failed("loop-log", state.log);
    else say(last ? "round " + last.round + " · ended " + last.ended + " · kpi " + last.kpi + " · delta " + last.delta : "no rounds yet");
    this.nightDigest(body, project, state.digest);
  },
  nightDigest(body, project, digest) {
    if (!digest) {
      body.createDiv({ cls: "medha-night-row is-empty", text: "no digest yet" });
      return;
    }
    if (digest.error) {
      body.createDiv({ cls: "medha-night-row is-warn", text: "digest could not be read: " + digest.error });
      return;
    }
    const d = parseDigest(digest.text, digest.name);
    const ready = readyRows(project).length;
    const head = body.createDiv({ cls: "medha-night-row" });
    head.createSpan({ text: "digest " + (d.date || digest.name) });
    const key = "night#" + project.slug;
    const pre = digest.native ? null : body.createEl("pre", { cls: "medha-night-pre" + (this.expanded.has(key) ? "" : " is-hidden"), text: digest.text });
    const open = head.createEl("button", { cls: "medha-link", text: digest.native ? "Open digest" : "Show digest" });
    open.onclick = async () => {
      if (pre) {
        this.expanded.has(key) ? this.expanded.delete(key) : this.expanded.add(key);
        pre.toggleClass("is-hidden", !this.expanded.has(key));
        return;
      }
      const file = this.app.vault.getAbstractFileByPath(digest.path);
      if (file) await this.app.workspace.getLeaf("tab").openFile(file);
    };
    if (d.attempts === 0 && ready) body.createDiv({ cls: "medha-night-row is-warn", text: "idle: 0 attempts, " + ready + " ready" });
    else body.createDiv({ cls: "medha-night-row", text: d.attempts === null ? "attempts unknown" : d.attempts + (d.attempts === 1 ? " attempt" : " attempts") });
    const list = body.createDiv({ cls: "medha-side-list" });
    collapseList(list, d.tasks, (t) => {
      const r = list.createDiv({ cls: "medha-night-task" });
      r.createSpan({ cls: "medha-side-title", text: t.slug });
      r.createSpan({ cls: "medha-chip", text: t.verdict });
    }, 4);
  }
});
const WAIT_TABS = ["rows", "pull requests", "night"];
const URL_IN_TEXT = /https?:\/\/[^\s)>\]]+/;

function nightWaits(view) {
  const s = view.plugin.settings;
  const found = { items: [], problems: [] };
  for (const p of view.projects) {
    if (s.project !== "all" && p.slug !== s.project) continue;
    const state = (view.state || {})[p.slug];
    const digest = state && state.digest;
    if (!state) found.problems.push(p.name + ": night files were not loaded");
    else if (digest && digest.unavailable) found.problems.push(p.name + ": night files cannot be read in this vault");
    else if (digest && digest.error) found.problems.push(p.name + ": digest could not be read: " + digest.error);
    else if (digest) {
      try {
        const d = parseDigest(digest.text, digest.name);
        if (d.attempts === null) throw new Error("no attempts line");
        for (const text of d.waits) found.items.push({ project: p, digest, text });
      } catch (err) {
        found.problems.push(p.name + ": digest " + digest.name + " is malformed: " + describeError(err));
      }
    }
  }
  return found;
}

function paneClass(view, name) {
  const on = WAIT_TABS.includes(view.waitTab) ? view.waitTab : "rows";
  return "medha-side-list" + (on === name ? "" : " is-hidden");
}

function drawPane(pane, name, draw) {
  try {
    draw();
  } catch (err) {
    console.error("Medha: cannot draw the " + name + " tab", err);
    pane.createDiv({ cls: "medha-empty is-warn", text: name + " could not be drawn: " + describeError(err) });
  }
}

Object.assign(BoardView.prototype, {
  waitingTabs(card, { head, tabs, list }, rows) {
    const pulls = rows.filter((t) => t.trace && t.trace.pr);
    const night = nightWaits(this);
    const sizes = { rows: rows.length, "pull requests": pulls.length, night: night.items.length };
    const on = WAIT_TABS.includes(this.waitTab) ? this.waitTab : "rows";
    const pullPane = card.createDiv({ cls: paneClass(this, "pull requests") });
    const nightPane = card.createDiv({ cls: paneClass(this, "night") });
    drawPane(pullPane, "pull requests", () => this.pullRows(pullPane, pulls));
    drawPane(nightPane, "night", () => this.nightRows(nightPane, night));
    for (const tab of WAIT_TABS) {
      const b = tabs.createEl("button", { cls: tab === on ? "is-on" : "", text: tab + " " + sizes[tab] });
      b.onclick = () => {
        this.waitTab = tab;
        this.render();
      };
    }
    const total = sizes.rows + sizes["pull requests"] + sizes.night;
    head.createSpan({ cls: "medha-count", text: String(total) });
    if (total) return;
    const pad = (n) => String(n).padStart(2, "0");
    const now = new Date();
    const clock = pad(now.getHours()) + ":" + pad(now.getMinutes());
    card.createDiv({ cls: "medha-empty", text: night.problems.length
      ? "nothing waits in rows or pull requests · night could not be read · checked " + clock
      : "nothing waits on you · checked " + clock });
  },
  pullRows(list, pulls) {
    if (!pulls.length) list.createDiv({ cls: "medha-empty", text: "No review row names a pull request." });
    for (const t of pulls) {
      const r = list.createDiv({ cls: "medha-side-row" });
      r.createSpan({ cls: "medha-dot", attr: { style: "background:hsl(" + hue(t.project) + " 60% 55%)" } });
      richText(r.createSpan({ cls: "medha-side-title" }), t.title);
      r.createSpan({ cls: "medha-chip", text: "PR #" + t.trace.pr });
      r.createSpan({ cls: "medha-when", text: "owner_merge: check GitHub" });
      r.onclick = () => (t.trace.url ? window.open(t.trace.url) : this.openAt(t.path, t.line));
    }
  },
  nightRows(list, night) {
    for (const problem of night.problems) list.createDiv({ cls: "medha-empty is-warn", text: problem });
    if (!night.items.length && !night.problems.length) list.createDiv({ cls: "medha-empty", text: "Nothing in the last digest." });
    for (const { project, digest, text } of night.items) {
      const r = list.createDiv({ cls: "medha-side-row" });
      r.createSpan({ cls: "medha-dot", attr: { style: "background:hsl(" + hue(project.slug) + " 60% 55%)" } });
      richText(r.createSpan({ cls: "medha-side-title" }), text);
      r.createSpan({ cls: "medha-chip", text: project.name });
      const url = text.match(URL_IN_TEXT);
      if (url) r.onclick = () => window.open(url[0]);
      else if (digest.native) r.onclick = () => this.openAt(digest.path);
    }
  },
  async openAt(path, line) {
    const file = this.app.vault.getAbstractFileByPath(path);
    if (file) await this.app.workspace.getLeaf("tab").openFile(file, line === undefined ? undefined : { eState: { line } });
  }
});
