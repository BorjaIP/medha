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
        failed.push(filePath + ": " + describeError(err));
        continue;
      }
      project.notes = noteRows(notes, root + "/" + slug + "/notes");
      projects.push(project);
    }
    projects.sort((a, b) => a.name.localeCompare(b.name));
    if (failed.length) throw new Error(failed.join("\n"));
    return projects;
  }
}

function describeError(err) {
  if (!err) return "unknown error";
  const message = err.message || String(err);
  const where = (err.stack || "").split("\n").find((l) => /main\.js:/.test(l));
  return where ? message + "\n" + where.trim() : message;
}
