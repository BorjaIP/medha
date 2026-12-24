const SORTS = {
  priority: (a, b) => (PRIORITY_RANK[a.priority] ?? 1) - (PRIORITY_RANK[b.priority] ?? 1) || a.line - b.line,
  newest: (a, b) => b.line - a.line,
  oldest: (a, b) => a.line - b.line,
  activity: (a, b) => stampOf(b).localeCompare(stampOf(a)) || b.line - a.line,
  title: (a, b) => a.title.localeCompare(b.title),
};

const stampOf = (t) => t.run.ended || t.run.started || "";

function sortTasks(tasks, status, mode) {
  if (mode && SORTS[mode]) return tasks.slice().sort(SORTS[mode]);
  return tasks.slice().sort((a, b) => {
    if (status === "review" || status === "done") return stampOf(b).localeCompare(stampOf(a));
    return SORTS.priority(a, b);
  });
}

function toDate(s) {
  const m = s && s.match(/^(\d{4})-(\d\d)-(\d\d)(?: (\d\d):(\d\d))?$/);
  return m ? new Date(+m[1], +m[2] - 1, +m[3], +(m[4] || 0), +(m[5] || 0)) : null;
}

function ago(s, now) {
  const d = s instanceof Date ? s : toDate(s);
  if (!d) return "";
  const mins = Math.max(0, Math.round(((now || new Date()) - d) / 60000));
  if (mins < 60) return mins + "m ago";
  if (mins < 1440) return Math.round(mins / 60) + "h ago";
  return Math.round(mins / 1440) + "d ago";
}

function waiting(s, now) {
  const age = ago(s, now);
  return age ? "waiting " + age.replace(/ ago$/, "") : "";
}

const STALE_HOURS = 12;

function factText(t, now) {
  const out = { claim: "", stale: "", pr: "" };
  const started = t.status === "in-progress" && !t.run.ended && / \d\d:\d\d$/.test(t.run.started || "") ? toDate(t.run.started) : null;
  if (started) {
    const hours = Math.max(0, (now - started) / 3600000);
    out.claim = "claimed " + hours.toFixed(1) + "h";
    if (hours > STALE_HOURS) out.stale = "stale";
  }
  out.pr = t.trace.prs.map((n) => "#" + n).join(" ");
  return out;
}

function traceFacts({ commits, prs }) {
  const facts = [];
  if (commits.some((c) => c.includes(".."))) facts.push("commits " + commits.join(", "));
  else if (commits.length) facts.push(commits.length + " commits");
  if (prs.length) facts.push("PR " + prs.map((n) => "#" + n).join(", "));
  return facts;
}

function splitCode(text) {
  const parts = [];
  const re = /`([^`\n]+)`/g;
  let last = 0;
  let m;
  while ((m = re.exec(text))) {
    if (m.index > last) parts.push({ text: text.slice(last, m.index) });
    parts.push({ text: m[1], code: true });
    last = m.index + m[0].length;
  }
  if (last < text.length) parts.push({ text: text.slice(last) });
  return parts;
}

function richText(el, text) {
  for (const p of splitCode(text)) {
    if (p.code) el.createEl("code", { text: p.text });
    else el.appendText(p.text);
  }
}


function noteTitle(name) {
  const stem = String(name || "").replace(/\.md$/i, "").replace(/[-_]+/g, " ").trim();
  return stem ? stem.charAt(0).toUpperCase() + stem.slice(1) : "";
}

function noteRows(files, prefix) {
  const base = String(prefix || "").replace(/\/+$/, "") + "/";
  const rows = [];
  for (const f of files || []) {
    const p = typeof f === "string" ? f : f && f.path;
    if (typeof p !== "string" || !p.startsWith(base) || !/\.md$/i.test(p)) continue;
    const rel = p.slice(base.length);
    const cut = rel.lastIndexOf("/");
    const mtime = f && typeof f === "object" && f.stat && typeof f.stat.mtime === "number" ? f.stat.mtime : 0;
    const row = { path: p, title: noteTitle(rel.slice(cut + 1)), folder: cut < 0 ? "" : rel.slice(0, cut) };
    if (mtime) row.mtime = mtime;
    if (row.title) rows.push(row);
  }
  rows.sort((a, b) => (b.mtime || 0) - (a.mtime || 0) || a.folder.localeCompare(b.folder) || a.title.localeCompare(b.title));
  return rows;
}

function collapseList(list, rows, drawRow, limit) {
  let open = false;
  const draw = () => {
    list.empty();
    for (const r of open ? rows : rows.slice(0, limit)) drawRow(r);
    if (rows.length > limit) {
      const more = list.createDiv({ cls: "medha-more medha-more-btn", text: open ? "Show fewer" : "+" + (rows.length - limit) + " more" });
      more.onclick = () => { open = !open; draw(); };
    }
  };
  draw();
}

function hue(slug) {
  let h = 0;
  for (const c of slug) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}
