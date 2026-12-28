const ROUND_END = /^\*\*Round-end:\*\*\s*(\d+)\s*·\s*ended\s+([^·]+?)\s*·\s*kpi\s+([^·]+?)\s*·\s*delta\s+(.+?)\s*$/;
const DAY_NAMES = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const OUTCOME_WORDS = /(?<![A-Za-z0-9_])outcome\s+(passed|ci|failed|budget-stop|aborted)(?![A-Za-z0-9_])/;

function parseLoopLog(text) {
  const rounds = [];
  for (const line of String(text || "").split(/\r?\n/)) {
    const m = line.match(ROUND_END);
    if (m) rounds.push({ round: Number(m[1]), ended: m[2], kpi: m[3], delta: m[4] });
  }
  return rounds;
}

function digestSections(text) {
  const sections = {};
  let name = "";
  for (const line of String(text || "").split(/\r?\n/)) {
    const head = line.match(/^##\s+(.+?)\s*$/);
    if (head) name = head[1].toLowerCase();
    else if (name) (sections[name] = sections[name] || []).push(line);
  }
  return sections;
}

function tableRows(lines) {
  const rows = (lines || []).filter((l) => l.trim().startsWith("|")).map((l) =>
    l.trim().replace(/^\||\|$/g, "").split(/(?<!\\)\|/).map((c) => c.replace(/\\\|/g, "|").trim()));
  return rows.slice(1).filter((r) => !r.every((c) => /^:?-+:?$/.test(c)));
}

function bullets(lines) {
  return (lines || []).map((l) => l.match(/^\s*[-*]\s+(.*\S)\s*$/)).filter(Boolean).map((m) => m[1].replace(/\\\|/g, "|"))
    .filter((w) => !/^nothing waits on you$/i.test(w));
}

function parseDigest(text, name) {
  const body = String(text || "");
  const sections = digestSections(body);
  const dated = (name || "").match(/\d{4}-\d\d-\d\d/) || body.match(/^(?:# Night digest |End: )(\d{4}-\d\d-\d\d)/m);
  const digest = { date: dated ? dated[1] || dated[0] : "", attempts: null, tasks: [], waits: [] };
  if (sections.attempts) {
    digest.tasks = tableRows(sections.attempts).map((r) => ({ slug: r[0], verdict: r[1] || "", pr: r[4] && r[4] !== "-" ? r[4] : "" }));
    digest.attempts = digest.tasks.length;
    digest.waits = bullets(sections["needs you"]);
    return digest;
  }
  const count = body.match(/^- attempts:\s*(\d+)\s*$/m);
  digest.tasks = tableRows(sections.tasks).map((r) => ({ slug: r[0], verdict: r[1] || "", pr: r[2] && r[2] !== "-" ? r[2] : "" }));
  digest.attempts = count ? Number(count[1]) : null;
  digest.waits = bullets(sections["what waits on you"]);
  return digest;
}

function parseWindow(value) {
  const clock = (s) => (/^([01]\d|2[0-3]):([0-5]\d)$/.test(s) ? Number(s.slice(0, 2)) * 60 + Number(s.slice(3)) : null);
  const [from, to] = String(value).split("-");
  const start = clock(from);
  const end = clock(to);
  if (start === null || end === null || String(value).split("-").length !== 2) throw new Error('night: expected HH:MM-HH:MM, got "' + value + '"');
  if (start === end) throw new Error('night: "' + value + '" opens and closes at the same minute');
  return { start, end };
}

function parseDays(value) {
  const bad = () => new Error('night-days: expected a comma list or a range of mon..sun, got "' + value + '"');
  const day = (s) => {
    const at = DAY_NAMES.indexOf(s.trim());
    if (at < 0) throw bad();
    return at;
  };
  const days = new Set();
  for (const item of String(value).split(",")) {
    const [from, to] = item.includes("-") ? item.split(/-(.*)/s).slice(0, 2).map(day) : [day(item), day(item)];
    for (let at = from; ; at = (at + 1) % 7) {
      days.add(at);
      if (at === to) break;
    }
  }
  return days;
}

function parseNight(fm) {
  return { window: fm.night ? parseWindow(fm.night) : null, days: fm["night-days"] ? parseDays(fm["night-days"]) : null };
}

function nextOpening(night, now) {
  if (!night.window) return null;
  const pad = (n) => String(n).padStart(2, "0");
  for (let ahead = 0; ahead <= 7; ahead++) {
    const at = new Date(now.getFullYear(), now.getMonth(), now.getDate() + ahead, Math.floor(night.window.start / 60), night.window.start % 60);
    if (at > now && (!night.days || night.days.has((at.getDay() + 6) % 7))) {
      return at.getFullYear() + "-" + pad(at.getMonth() + 1) + "-" + pad(at.getDate()) + " " + pad(at.getHours()) + ":" + pad(at.getMinutes());
    }
  }
  return null;
}

function outcomeOf(t) {
  for (const text of [t.runText, t.note]) {
    const m = String(text || "").match(OUTCOME_WORDS);
    if (m) return m[1];
  }
  return null;
}

function readyRows(project) {
  const satisfied = (slug) => project.tasks.some((o) => o.slug === slug && (o.status === "done" || (o.status === "review" && outcomeOf(o) === "passed")));
  const waitingOn = (t) => String(t.blocked_by || "").split(",").filter(Boolean).some((entry) =>
    entry.startsWith("external:") ? entry.slice(9).trim() : !satisfied(entry));
  return project.tasks.filter((t) => t.status === "backlog" && t.owner === "agent" && !waitingOn(t));
}

function safeCard(view, parent, title, draw) {
  const card = parent.createDiv({ cls: "medha-card" });
  try {
    draw.call(view, card);
  } catch (err) {
    console.error("Medha: cannot draw " + title, err);
    card.empty();
    card.toggleClass("medha-error", true);
    card.createDiv({ cls: "medha-empty", text: title + " could not be drawn: " + describeError(err) });
  }
  return card;
}

Object.assign(module.exports, { parseLoopLog, parseDigest, parseNight, nextOpening, readyRows, safeCard });
