const BLOCK_RANK = { Title: 0, Description: 1, Acceptance: 2, Check: 3, Scope: 4, Run: 5, Worktree: 6, Baseline: 7, Trace: 8, Rejected: 9, Optimizing: 10, Note: 11, Budget: 12, Plan: 13, Origin: 15 };
const CONTROL = /[\x00-\x08\x0b\x0c\x0e-\x1f]/;
const CREDENTIAL = /\.env\b|(?:token|secret|passw(?:or)?d|api[-_ ]?key|credential)s?\s*[:=]|[A-Za-z0-9+/_-]{32,}|\b(?:ghp|gho|sk|xox[bp])[-_][A-Za-z0-9-]{10,}/i;

const splitLines = (text) => text.match(/[^\n]*\n|[^\n]+/g) || [];
const bare = (line) => line.replace(/\r?\n$/, "");
const eolOf = (text) => ((text.match(/\r\n/g) || []).length > (text.match(/(?<!\r)\n/g) || []).length ? "\r\n" : "\n");

function insertAfter(lines, at, text, eol) {
  if (lines[at].endsWith("\n")) {
    lines.splice(at + 1, 0, text + eol);
  } else {
    lines[at] += eol;
    lines.splice(at + 1, 0, text);
  }
}

function runIsOpen(run) {
  return !run.split(" · ").some((part) => {
    const p = part.trim();
    return p.startsWith("ended ") && /^\d/.test(p.slice(6).trimStart());
  });
}

function withEnded(run, ended) {
  const parts = run.split(" · ").filter((p) => !p.trimStart().startsWith("ended"));
  const at = parts.findIndex((p) => p.startsWith("started ") || p.startsWith("verified "));
  if (at < 0) parts.push("ended " + ended);
  else parts.splice(at + 1, 0, "ended " + ended);
  return parts.join(" · ");
}

function releaseReason(reason) {
  const why = String(reason).replace(/[\r\n\t]/g, " ").trim();
  if (!why) throw new Error("A release needs a reason");
  if (CONTROL.test(why)) throw new Error("The reason has control characters");
  if (CREDENTIAL.test(why)) throw new Error("The reason looks like it names a credential: write it without");
  return why;
}

function scanBlocks(lines, head) {
  const blocks = [];
  let lead = null;
  let end = head + 1;
  for (let i = head + 1; i < lines.length; i++) {
    const line = bare(lines[i]);
    if (/^[ \t]*$/.test(line)) continue;
    if (!/^[ \t]/.test(line)) break;
    const m = line.match(/^([ \t]*)\*\*([^*:]+):\*\*/);
    if (m) blocks.push({ name: m[2], indent: m[1], line: i, end: i });
    else if (end !== i) continue;
    else if (blocks.length) blocks[blocks.length - 1].end = i;
    else lead = i;
    end = i + 1;
  }
  return { blocks, lead };
}

const blockValue = (lines, b) => lines.slice(b.line, b.end + 1)
  .map((l, i) => (i ? bare(l) : bare(l).replace(/^[ \t]*\*\*[^*:]+:\*\*/, "")).trim()).filter(Boolean).join(" ");

function releaseTask(text, slug, reason, now, drawn) {
  const why = releaseReason(reason);
  const lines = splitLines(text);
  const tokens = (line) => bare(line).split(/[ \t]+/);
  const head = lines.findIndex((l) => /^- \[[ xX]\] #task(?:[ \t]|$)/.test(bare(l)) && tokens(l).includes("slug::" + slug));
  if (head < 0) throw new Error("Task not found: " + slug);
  const statuses = tokens(lines[head]).filter((tok) => /^status::./.test(tok));
  if (statuses.length !== 1) throw new Error(slug + " needs exactly one status:: field");
  const status = statuses[0].slice(8);
  if (drawn && status !== drawn) throw new Error("The row changed, refresh");
  const { blocks, lead } = scanBlocks(lines, head);
  const run = blocks.filter((b) => b.name === "Run").pop();
  const value = run ? blockValue(lines, run) : "";
  const open = Boolean(run) && runIsOpen(value);
  if (!(status === "in-progress" || status === "blocked" || (status === "backlog" && open))) {
    throw new Error(slug + " cannot be released: it is " + status + ", not in-progress, blocked or backlog with an open run (a task in review goes back with --reopen)");
  }
  if (open && run.end > run.line) throw new Error("A Run on several lines cannot be edited here: use medha done --release");
  lines[head] = lines[head].replace(/(?<=[ \t])status::[^ \t\r\n]+/, "status::backlog").replace(/^- \[[xX]\]/, "- [ ]");
  if (open) lines[run.line] = lines[run.line].replace(/^([ \t]*\*\*Run:\*\*) ?[^\r\n]*/, (_, pre) => pre + " " + withEnded(value, now) + " · released");
  const upTo = blocks.filter((b) => (BLOCK_RANK[b.name] ?? 14) <= BLOCK_RANK.Note);
  const anchor = upTo.length ? upTo[upTo.length - 1].end : (lead ?? head);
  const indent = blocks.length ? blocks[0].indent : "  ";
  insertAfter(lines, anchor, indent + "**Note:** Released: " + safeText(why), eolOf(text));
  return lines.join("");
}

function appendReleased(logText, month, slug, reason, now) {
  const line = "- " + now + " · released · " + slug + " · " + safeText(releaseReason(reason));
  if (logText === null) return "# Log " + month + "\n\n" + line + "\n";
  const lines = splitLines(logText);
  if (!lines.length) return line;
  insertAfter(lines, lines.length - 1, line, eolOf(logText));
  return lines.join("");
}

Object.assign(module.exports, { releaseTask, appendReleased });
