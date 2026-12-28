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
