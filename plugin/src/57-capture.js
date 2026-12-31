function parseCapture(line) {
  let type = "chore";
  const unknown = [];
  const title = String(line).replace(/(^|\s)#([^\s#]+)/g, (whole, lead, word) => {
    if (!TYPES.includes(word)) {
      unknown.push("#" + word);
      return whole;
    }
    type = word;
    return lead;
  }).replace(/\s+/g, " ").trim();
  if (unknown.length) throw new Error(unknown.join(" ") + " is not a type. Use one of " + TYPES.map((x) => "#" + x).join(", ") + ".");
  if (!/[a-z0-9]/.test(title.normalize("NFD").toLowerCase())) throw new Error("nothing to make a slug from");
  return { title, type };
}

Object.assign(BoardView.prototype, {
  captureTarget() {
    const current = this.plugin.settings.project;
    return this.projects.find((p) => p.slug === current) || this.projects.find((p) => p.status === "active") || this.projects[0];
  },
  async leaseHeld(project) {
    const adapter = this.app.vault.adapter;
    return Boolean(adapter) && (await adapter.exists(project.path.replace(/\/project\.md$/, "/.medha/run.lock")));
  },
  async capture(project, line) {
    const { title, type } = parseCapture(line);
    const vault = this.app.vault;
    if (await this.leaseHeld(project)) throw new Error("the night holds the lease");
    const file = vault.getAbstractFileByPath(project.path);
    if (!file) throw new Error("Project note not found: " + project.path);
    let slug = "";
    await vault.process(file, (data) => {
      if (!parseFrontmatter(data.split(/\r?\n/)).end) throw new Error(project.path + " cannot be parsed: no frontmatter");
      parseProject(data, project.slug, project.path);
      const added = addTask(data, { title, type });
      slug = added.slug;
      return added.text;
    });
    if (await this.leaseHeld(project).catch(() => false)) new Notice("The night started during the capture. The row " + slug + " stays in the backlog.");
    return slug;
  },
  captureBox(parent) {
    const project = this.captureTarget();
    if (!project) return;
    const box = parent.createDiv({ cls: "medha-capture" });
    const input = box.createEl("input", { cls: "medha-capture-input", type: "text", placeholder: "Capture into " + project.slug + "…" });
    const log = box.createDiv({ cls: "medha-capture-log" });
    const show = (error) => {
      log.empty();
      if (error) log.createDiv({ cls: "medha-capture-error", text: error });
      for (const c of this.captures || []) log.createDiv({ cls: "medha-capture-row", text: c.slug + " · " + c.at });
    };
    show();
    input.onkeydown = async (e) => {
      if (e.key !== "Enter" || e.isComposing || this.capturing) return;
      e.preventDefault();
      this.capturing = true;
      input.disabled = true;
      try {
        const slug = await this.capture(project, input.value);
        const at = new Date().toTimeString().slice(0, 5);
        this.captures = [{ slug, at }].concat(this.captures || []).slice(0, 3);
        input.value = "";
        await this.refresh();
      } catch (err) {
        show(err && err.message ? err.message : String(err));
      } finally {
        this.capturing = false;
        input.disabled = false;
      }
    };
  }
});

Object.assign(module.exports, { parseCapture });
