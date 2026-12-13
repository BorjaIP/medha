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
