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
    const week = this.motionOf(s.project);
    if (week) head.createSpan({ cls: "medha-count", text: weeklyLine(week.weekly) });
    const table = card.createDiv({ cls: "medha-table" });
    const hd = table.createDiv({ cls: "medha-tr is-head" });
    for (const c of ["Project", "Status", "Progress", "Review", "Open"]) hd.createDiv({ text: c });
    for (const p of this.projects) {
      const done = p.tasks.filter((t) => t.status === "done").length;
      const pct = p.tasks.length ? Math.round((100 * done) / p.tasks.length) : 0;
      const tr = table.createDiv({ cls: "medha-tr is-click" + (s.project === p.slug ? " is-on" : "") });
      const name = tr.createDiv({ cls: "medha-td-name" });
      const ring = this.motionOf(p.slug);
      if (ring) name.createSpan({ cls: "medha-donut", attr: { style: "background:" + ring.donut.css, title: ring.donut.title } });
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
