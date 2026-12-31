const STUCK_HOURS = 48;
const escapeRegExp = (text) => String(text).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function stuckRows(tasks, now) {
  const rows = [];
  for (const t of tasks) {
    if (t.status !== "in-progress" && t.status !== "review") continue;
    const plain = (t.traceText || "").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/`/g, "");
    const said = (word) => t.trace.prs.find((n) => new RegExp("(?:/pull/|PR #)" + escapeRegExp(n) + "(?!\\w)[\\s·,:-]*(?:(?:was|is|got|has been)\\s+)?" + word + "\\b", "i").test(plain));
    const last = toDate(stampOf(t));
    const old = Boolean(last) && now - last > STUCK_HOURS * 3600000;
    const done = "medha done --project " + t.project + " " + t.slug;
    const add = (reason, action, command) => rows.push({ task: t, reason, action, command: command || "" });
    const merged = t.status === "in-progress" && said("merged");
    const closed = t.status === "in-progress" && said("closed");
    if (merged) add("merged: PR #" + merged, "close", done + " --merged " + merged + ' --lesson "<lesson>"');
    else if (closed) add("closed: PR #" + closed, "release");
    else if (old && t.status === "review") add("stale: in review, last activity " + ago(last, now), "reopen", done + ' --reopen "<reason>"');
    else if (old && !t.run.branch && !t.trace.pr) add("stuck: no branch and no PR, last activity " + ago(last, now), "release");
    else if (old) add("stale: last activity " + ago(last, now), "release");
  }
  return rows;
}

class ReleaseModal extends Modal {
  constructor(app, task, onSubmit) {
    super(app);
    this.task = task;
    this.onSubmit = onSubmit;
    this.reason = "";
  }

  onOpen() {
    const { contentEl } = this;
    contentEl.addClass("medha-modal");
    contentEl.createEl("h2", { text: "Release this task?" });
    richText(contentEl.createDiv({ cls: "medha-modal-hint" }), this.task.title);
    new Setting(contentEl).setName("Reason").setDesc("Written to the task as a note and to the log. It goes back to the backlog.").addText((t) => {
      t.onChange((v) => (this.reason = v));
      t.inputEl.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); this.submit(); } });
      setTimeout(() => t.inputEl.focus(), 0);
    });
    this.error = contentEl.createDiv({ cls: "medha-modal-error" });
    const row = contentEl.createDiv({ cls: "modal-button-container" });
    row.createEl("button", { cls: "mod-warning", text: "Release" }).onclick = () => this.submit();
    row.createEl("button", { text: "Cancel" }).onclick = () => this.close();
  }

  async submit() {
    if (!this.reason.trim()) {
      this.error.setText("Write a reason first.");
      return;
    }
    try {
      await this.onSubmit(this.reason);
      this.close();
    } catch (e) {
      this.error.setText(describeError(e));
    }
  }

  onClose() {
    this.contentEl.empty();
  }
}

Object.assign(BoardView.prototype, {
  stuckCard(parent, tasks, now) {
    safeCard(this, parent, "Not moving", (card) => {
      card.createDiv({ cls: "medha-card-head" }).createEl("h2", { text: "Not moving" });
      const list = card.createDiv({ cls: "medha-side-list" });
      const rows = stuckRows(tasks, now);
      if (!rows.length) list.createDiv({ cls: "medha-empty", text: "nothing is stuck" });
      else collapseList(list, rows, (r) => this.stuckEntry(list, r), 6);
    });
  },
  stuckEntry(list, r) {
    const t = r.task;
    const row = list.createDiv({ cls: "medha-stuck-row" });
    const line = row.createDiv({ cls: "medha-side-row" });
    richText(line.createSpan({ cls: "medha-side-title" }), t.title);
    line.createSpan({ cls: "medha-chip is-warn", text: r.reason });
    const why = r.action === "release" ? this.leaseWhy(t.project) : "";
    const label = { close: "Copy close command", reopen: "Copy reopen command", release: "Release" }[r.action];
    const button = line.createEl("button", { cls: r.action === "release" ? "mod-warning" : "", text: label });
    if (why) {
      button.disabled = true;
      row.createDiv({ cls: "medha-stuck-why", text: why });
    }
    button.onclick = r.action === "release"
      ? () => new ReleaseModal(this.app, t, (reason) => this.releaseRow(t, reason)).open()
      : async () => {
        await navigator.clipboard.writeText(r.command);
        new Notice("Command copied");
      };
  },
  leaseWhy(slug) {
    const state = (this.state || {})[slug];
    const lock = state && state.lock;
    if (!state || !("lock" in state) || (lock && lock.unavailable)) return "the night lease cannot be read in this vault";
    if (lock && lock.error) return "the night lease could not be read: " + lock.error;
    return lock ? "the night holds the lease" : "";
  },
  async releaseRow(t, reason, now = new Date()) {
    const vault = this.app.vault;
    const dir = t.path.replace(/\/project\.md$/, "");
    if (!vault.adapter) throw new Error("This vault cannot tell whether the night holds the lease");
    if (await vault.adapter.exists(dir + "/.medha/run.lock")) throw new Error("The night holds the lease (.medha/run.lock): try again when it ends");
    const file = vault.getAbstractFileByPath(t.path);
    if (!file) throw new Error("Project note not found: " + t.path);
    const p = (n) => String(n).padStart(2, "0");
    const stamp = now.getFullYear() + "-" + p(now.getMonth() + 1) + "-" + p(now.getDate()) + " " + p(now.getHours()) + ":" + p(now.getMinutes());
    await vault.process(file, (data) => releaseTask(data, t.slug, reason, stamp, t.status));
    try {
      const month = stamp.slice(0, 7);
      const at = dir + "/logs/" + month + ".md";
      const log = vault.getAbstractFileByPath(at);
      if (log) await vault.process(log, (data) => appendReleased(data, month, t.slug, reason, stamp));
      else {
        if (!(await vault.adapter.exists(dir + "/logs"))) await vault.createFolder(dir + "/logs");
        await vault.create(at, appendReleased(null, month, t.slug, reason, stamp));
      }
    } catch (err) {
      new Notice(t.slug + " was released but not logged: " + describeError(err));
    }
    new Notice("Released: " + t.slug);
    await this.refresh();
  }
});

Object.assign(module.exports, { stuckRows });
