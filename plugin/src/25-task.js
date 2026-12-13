const PRIORITIES = ["high", "medium", "low"];
const TYPES = ["feature", "fix", "research", "chore"];
const TAG_LIKE = /<\/?[A-Za-z][A-Za-z0-9._:-]*(?:\s[^<>`]*)?\/?>/g;

function safeText(text) {
  return text
    .split(/(`[^`]*`)/)
    .map((part, i) => (i % 2 ? part : part.replace(TAG_LIKE, (m) => "`" + m + "`")))
    .join("");
}

function slugify(title) {
  const words = title
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .split(/[^a-z0-9]+/)
    .filter(Boolean)
    .slice(0, 5);
  return words.join("-") || "task";
}

function uniqueSlug(base, taken) {
  let slug = base;
  for (let n = 2; taken.has(slug); n++) slug = base + "-" + n;
  return slug;
}

const oneLine = (text, max) => String(text || "").replace(/\s+/g, " ").trim().slice(0, max);

function buildTaskBlock(t) {
  const title = oneLine(t.title, 80);
  if (!title) throw new Error("A task needs a title");
  const priority = PRIORITIES.includes(t.priority) ? t.priority : "medium";
  const type = TYPES.includes(t.type) ? t.type : "chore";
  const lines = [
    "- [ ] #task owner::me status::backlog priority::" + priority + " type::" + type + " slug::" + t.slug,
    "  **Title:** " + safeText(title),
  ];
  const description = oneLine(t.description, 500);
  if (description) lines.push("  **Description:** " + safeText(description));
  return lines.join("\n");
}

function addTask(text, input) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const taken = new Set([...text.matchAll(/slug::(\S+)/g)].map((m) => m[1]));
  const slug = uniqueSlug(slugify(input.title), taken);
  const block = buildTaskBlock(Object.assign({}, input, { slug })).split("\n");
  const lines = text.split(/\r?\n/);
  const head = lines.findIndex((l) => /^## Tasks\s*$/.test(l));
  if (head < 0) {
    const body = text.replace(/\s+$/, "");
    return { slug, text: body + eol + eol + "## Tasks" + eol + eol + block.join(eol) + eol };
  }
  let end = lines.findIndex((l, i) => i > head && /^## /.test(l));
  if (end < 0) end = lines.length;
  let last = head;
  for (let i = head + 1; i < end; i++) if (lines[i].trim()) last = i;
  lines.splice(last + 1, 0, "", ...block);
  return { slug, text: lines.join(eol) };
}

function runCommand(t) {
  if (t.status === "backlog" || t.status === "in-progress") return "/medha-run task:" + t.slug + " project:" + t.project;
  return t.status === "review" ? "/medha-done " + t.slug + " project:" + t.project : "";
}

function removeTask(text, slug) {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((l) => /^- \[( |x|X)\] #task\b/.test(l) && l.split(/\s+/).includes("slug::" + slug));
  if (start < 0) throw new Error("Task not found: " + slug);
  if (!lines[start].split(/\s+/).includes("owner::me")) throw new Error("Only your own tasks can be deleted");
  if (lines[start].split(/\s+/).includes("status::in-progress")) throw new Error("A task in progress cannot be deleted");
  let end = start + 1;
  while (end < lines.length && !/^\S/.test(lines[end])) end++;
  while (end - 1 > start && !lines[end - 1].trim()) end--;
  lines.splice(start, end - start);
  if (start > 0 && !lines[start - 1].trim() && (start >= lines.length || !lines[start].trim())) lines.splice(start, 1);
  return lines.join(eol);
}
