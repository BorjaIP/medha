class BoardView extends ItemView {
  constructor(leaf, plugin) {
    super(leaf);
    this.plugin = plugin;
    this.projects = [];
    this.expanded = new Set();
    this.query = "";
    this.error = "";
  }
  getViewType() { return VIEW_TYPE; }
  getDisplayText() { return "Medha"; }
  getIcon() { return ICON_ID; }

  async onOpen() {
    this.contentEl.addClass("medha-root");
    await this.refresh();
  }

  async refresh() {
    try {
      this.projects = await this.plugin.loadProjects();
      this.error = "";
    } catch (err) {
      this.error = describeError(err);
      console.error("Medha: cannot read the board", err);
    }
    this.render();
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

  banner(parent, message) {
    const card = parent.createDiv({ cls: "medha-card medha-error" });
    card.createEl("h2", { text: "The board could not be read" });
    card.createEl("pre", { cls: "medha-error-text", text: message });
    card.createDiv({ cls: "medha-empty", text: "The vault is fine: this is the plugin. Copy this text into an issue." });
    const retry = card.createEl("button", { text: "Try again", cls: "mod-cta" });
    retry.onclick = () => this.refresh();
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
    if (this.error) this.banner(page, this.error);
    this.header(page, now);
    this.statCards(page, stats);
    const grid = page.createDiv({ cls: "medha-grid" });
    const main = grid.createDiv({ cls: "medha-main" });
    const side = grid.createDiv({ cls: "medha-side" });
    this.taskCard(main, tasks);
    this.progressCard(main);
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
    if (t.trace.commits.length) facts.push(t.trace.commits.length + " commits");
    if (t.trace.pr) facts.push("PR #" + t.trace.pr);
    if (facts.length) d.createDiv({ cls: "medha-facts", text: facts.join(" · ") });
    const actions = d.createDiv({ cls: "medha-task-actions" });
    const open = actions.createEl("button", { cls: "medha-open", text: "Open in note" });
    open.onclick = async (e) => {
      e.stopPropagation();
      const file = this.app.vault.getAbstractFileByPath(t.path);
      if (file) await this.app.workspace.getLeaf("tab").openFile(file, { eState: { line: t.line } });
    };
    if (t.owner === "me" && t.status !== "in-progress") {
      const del = actions.createEl("button", { cls: "medha-delete", text: "Delete task" });
      del.onclick = (e) => {
        e.stopPropagation();
        this.deleteTask(t);
      };
    }
  }
}
