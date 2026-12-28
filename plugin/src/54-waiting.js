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
