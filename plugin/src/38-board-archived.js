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
