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
    try {
      this.motion = computeMotion(this.projects, this.state, new Date());
    } catch (err) {
      this.motion = null;
      console.error("Medha: cannot compute the motion stats", err);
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
