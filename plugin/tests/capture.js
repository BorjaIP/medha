"use strict";
const assert = require("assert");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { FakeEl, fakeVault, medha, boardView, loadPlugin, suite, notices } = require("./fake");

const { t, finish } = suite();

const repo = path.join(__dirname, "..", "..", "tests", "fixtures");
const { parseCapture } = loadPlugin();
const placeholders = [];
const makeEl = FakeEl.prototype.createEl;
FakeEl.prototype.createEl = function (tag, opts) {
  if (opts && opts.placeholder) placeholders.push(opts.placeholder);
  return makeEl.call(this, tag, opts);
};
const quiet = async (fn) => {
  const report = console.error;
  console.error = () => {};
  try { return await fn(); } finally { console.error = report; }
};

function atlas() {
  const src = fs.mkdtempSync(path.join(os.tmpdir(), "medha-capture-"));
  const dir = path.join(src, "medha", "atlas");
  fs.mkdirSync(path.join(dir, "notes"), { recursive: true });
  fs.copyFileSync(path.join(repo, "plugin", "project.md"), path.join(dir, "project.md"));
  for (const name of ["anti-vision.md", "taste.md"]) fs.copyFileSync(path.join(repo, "with-notes", "notes", name), path.join(dir, "notes", name));
  const vault = fakeVault(src);
  fs.rmSync(src, { recursive: true, force: true });
  return Object.assign(vault, { file: path.join(vault.root, "medha", "atlas", "project.md") });
}

async function open(settings, change) {
  const vault = atlas();
  if (change) change(vault);
  const { view } = boardView(vault, settings);
  await quiet(() => view.refresh());
  return { view, vault };
}

async function enter(view, line) {
  const input = view.contentEl.find("medha-capture-input");
  input.value = line;
  await quiet(() => input.onkeydown({ key: "Enter", preventDefault() {} }));
  return input;
}

const backlog = (vault) => Number(medha(["index", vault.file], vault).stdout.match(/^counts backlog=(\d+)$/m)[1]);

t("a line gives a title and a type, and refuses what it cannot file", () => {
  assert.deepStrictEqual(parseCapture("Fix login #fix"), { title: "Fix login", type: "fix" });
  assert.deepStrictEqual(parseCapture("  Look  at   it "), { title: "Look at it", type: "chore" });
  assert.deepStrictEqual(parseCapture("#research  how it works"), { title: "how it works", type: "research" });
  assert.throws(() => parseCapture("#nope thing"), /#nope is not a type\. Use one of #feature, #fix, #research, #chore\./);
  assert.throws(() => parseCapture("¡¿!"), /nothing to make a slug from/);
  assert.throws(() => parseCapture("#fix"), /nothing to make a slug from/);
  assert.strictEqual(parseCapture("Árbol #feature").title, "Árbol");
});

t("a capture appends the row, a second one gets -2, and lint stays quiet about both", async () => {
  const { view, vault } = await open({ project: "atlas" });
  const before = medha(["lint", vault.file], vault);
  assert.strictEqual(before.status, 0);
  await enter(view, "Fix login #fix");
  await enter(view, "Fix login #fix");
  const text = fs.readFileSync(vault.file, "utf8");
  assert.ok(text.includes("- [ ] #task owner::me status::backlog priority::medium type::fix slug::fix-login\n  **Title:** Fix login\n"));
  assert.ok(text.includes("type::fix slug::fix-login-2\n  **Title:** Fix login\n"));
  const after = medha(["lint", vault.file], vault);
  assert.strictEqual(after.status, 0, after.stderr);
  assert.strictEqual(after.stdout + after.stderr, before.stdout + before.stderr);
});

t("a refusal leaves the file byte-identical and says why", async () => {
  const { view, vault } = await open({ project: "atlas" });
  const original = fs.readFileSync(vault.file);
  for (const [line, message] of [["¡¿!", /nothing to make a slug from/], ["#nope thing", /#nope is not a type/]]) {
    await enter(view, line);
    assert.ok(view.contentEl.texts().some((x) => message.test(x)), line);
    assert.ok(fs.readFileSync(vault.file).equals(original), line);
  }
  vault.process = async () => { throw new Error("read-only vault"); };
  await enter(view, "Fix login #fix");
  assert.ok(view.contentEl.texts().includes("read-only vault"));
  assert.ok(fs.readFileSync(vault.file).equals(original));
});

t("the night's lease and a note with no frontmatter both stop a capture", async () => {
  const { view, vault } = await open({ project: "atlas" }, (v) => {
    fs.mkdirSync(path.join(v.root, "medha", "atlas", ".medha"));
    fs.writeFileSync(path.join(v.root, "medha", "atlas", ".medha", "run.lock"), "4242\n");
  });
  const original = fs.readFileSync(vault.file);
  await enter(view, "Fix login #fix");
  assert.ok(view.contentEl.texts().includes("the night holds the lease"));
  assert.ok(fs.readFileSync(vault.file).equals(original));

  const bare = await open({ project: "atlas" });
  fs.writeFileSync(bare.vault.file, "## Tasks\n");
  await enter(bare.view, "Fix login #fix");
  assert.ok(bare.view.contentEl.texts().some((x) => /cannot be parsed/.test(x)));
  assert.strictEqual(fs.readFileSync(bare.vault.file, "utf8"), "## Tasks\n");
});

t("two captures raise the backlog by two and the box lists them newest first", async () => {
  const { view, vault } = await open({ project: "all" });
  const was = backlog(vault);
  await enter(view, "Fix login #fix");
  await enter(view, "Write the docs #research");
  assert.strictEqual(backlog(vault), was + 2);
  const said = view.contentEl.texts();
  const rows = said.filter((x) => /^(fix-login|write-the-docs) · \d\d:\d\d$/.test(x));
  assert.deepStrictEqual(rows.map((x) => x.split(" · ")[0]), ["write-the-docs", "fix-login"]);
  assert.strictEqual(placeholders[placeholders.length - 1], "Capture into atlas…");
  assert.ok(said.includes("Fix login"), "the board shows the new row");
});

t("a second Enter while the first capture is still refreshing writes nothing and lists one line", async () => {
  const { view, vault } = await open({ project: "atlas" });
  const input = view.contentEl.find("medha-capture-input");
  let release;
  const gate = new Promise((resolve) => { release = resolve; });
  const refresh = view.refresh.bind(view);
  view.refresh = async () => { await gate; return refresh(); };
  input.value = "Fix login #fix";
  const enter1 = { key: "Enter", preventDefault() {} };
  const first = quiet(() => input.onkeydown(enter1));
  while (!fs.readFileSync(vault.file, "utf8").includes("slug::fix-login")) await new Promise((resolve) => setImmediate(resolve));
  assert.strictEqual(input.disabled, true);
  input.value = "Fix login #fix";
  await input.onkeydown(enter1);
  release();
  await first;
  const text = fs.readFileSync(vault.file, "utf8");
  assert.strictEqual(text.match(/slug::fix-login\b/g).length, 1);
  assert.ok(!text.includes("slug::fix-login-2"));
  assert.strictEqual(input.disabled, false);
  assert.strictEqual(view.contentEl.texts().filter((x) => /^fix-login(-2)? · \d\d:\d\d$/.test(x)).length, 1);
});
t("a lease taken while the row is written leaves the row and tells the person", async () => {
  const { view, vault } = await open({ project: "atlas" });
  let written = false;
  const write = vault.process;
  vault.process = async (...args) => { const out = await write(...args); written = true; return out; };
  const exists = vault.adapter.exists;
  vault.adapter.exists = async (p) => (/run\.lock$/.test(p) ? written : exists(p));
  notices.length = 0;
  await enter(view, "Fix login #fix");
  assert.ok(notices.some((x) => /night started during the capture.*fix-login/.test(x)), JSON.stringify(notices));
  assert.ok(fs.readFileSync(vault.file, "utf8").includes("slug::fix-login\n"));
  assert.ok(view.contentEl.texts().some((x) => /^fix-login · \d\d:\d\d$/.test(x)));
});

finish("capture");
