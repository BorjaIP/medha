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
