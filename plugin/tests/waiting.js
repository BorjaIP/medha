"use strict";
const assert = require("assert");
const path = require("path");
const { FakeEl, fakeVault, boardView, suite } = require("./fake");

const { t, finish } = suite();
const fixture = path.join(__dirname, "fixtures", "waiting");

async function open(settings, change) {
  const vault = fakeVault(fixture);
  if (change) change(vault);
  const { view, opened } = boardView(vault, settings);
  const report = console.error;
  console.error = () => {};
  try { await view.refresh(); } finally { console.error = report; }
  return { view, opened };
}

const card = (view) => {
  const el = new FakeEl();
  const slug = view.plugin.settings.project;
  const scope = view.projects.flatMap((p) => (slug === "all" || p.slug === slug ? p.tasks : []));
  view.reviewCard(el, scope);
  return el.kids()[0];
};

const pane = (el, i) => el.kids().filter((k) => k.classes.has("medha-side-list"))[i];
const shown = (el) => el.kids().filter((k) => k.classes.has("medha-side-list") && !k.classes.has("is-hidden"));
const opens = [];
global.window = { open: (url) => opens.push(url) };

t("rows only: the count is the rows and the rows tab lists them", async () => {
  const { view } = await open({ project: "rowsonly" });
  const el = card(view);
  const said = el.texts();
  assert.ok(said.includes("Waiting on you"));
  assert.deepStrictEqual(said.filter((x) => /^(rows|pull requests|night) \d+$/.test(x)), ["rows 2", "pull requests 0", "night 0"]);
  assert.ok(said.includes("2"));
  assert.ok(said.includes("First review") && said.includes("Second review"));
  assert.ok(pane(el, 1).texts().includes("No review row names a pull request."));
  assert.ok(!said.some((x) => x.startsWith("nothing waits")));
});

t("a review row with a PR URL shows owner_merge and opens the URL, one without opens its note", async () => {
  const { view, opened } = await open({ project: "withpr" });
  const el = card(view);
  assert.ok(el.texts().includes("rows 3") && el.texts().includes("pull requests 2"));
  const pulls = pane(el, 1);
  assert.deepStrictEqual(pulls.texts().filter((x) => x.startsWith("owner_merge")), ["owner_merge: check GitHub", "owner_merge: check GitHub"]);
  assert.ok(pulls.texts().includes("PR #12") && pulls.texts().includes("PR #13"));
  assert.ok(!pulls.texts().includes("Plain review"));
  const [linked, bare] = pulls.kids();
  linked.onclick();
  assert.deepStrictEqual(opens, ["https://github.com/example/withpr/pull/12"]);
  await bare.onclick();
  assert.strictEqual(opened[0].file.path, "medha/withpr/project.md");
  assert.ok(opened[0].state.eState.line > 0);
});

t("a digest with two waits fills the night tab and the count is the sum", async () => {
  const { view, opened } = await open({ project: "twowaits" });
  const el = card(view);
  assert.ok(el.texts().includes("night 2") && el.texts().includes("rows 0"));
  assert.ok(el.texts().includes("2"));
  const night = pane(el, 2);
  assert.ok(night.texts().includes("fix-a") && night.texts().includes(" ended red with no pull request"));
  night.kids()[1].onclick();
  assert.strictEqual(opens[opens.length - 1], "https://github.com/example/twowaits/pull/9");
  assert.strictEqual(night.kids()[0].onclick, undefined, "a legacy digest is not indexed and has nothing to open");
  assert.strictEqual(opened.length, 0);
  const sum = await open({ project: "all" });
  const all = card(sum.view);
  const total = ["rows", "pull requests", "night"].map((n) => Number(all.texts().find((x) => x.startsWith(n + " ")).split(" ").pop()));
  assert.deepStrictEqual(total, [6, 2, 2]);
  assert.ok(all.texts().includes("10"));
});

t("a malformed digest breaks only the night tab", async () => {
  const { view } = await open({ project: "malformed" });
  const el = card(view);
  const said = el.texts();
  assert.ok(said.includes("rows 1") && said.includes("Only review"));
  assert.ok(said.some((x) => /^Malformed: digest digest-2026-12-20\.md is malformed: no attempts line/.test(x)));
  assert.ok(!said.includes("this line must not be trusted"));
  assert.ok(said.includes("night 0") && said.includes("1"));
  assert.ok(!said.some((x) => x.startsWith("nothing waits")));
});

t("an unreadable digest shows its own error and the rows tab still lists", async () => {
  const { view } = await open({ project: "twowaits" }, (vault) => {
    const read = vault.adapter.read;
    vault.adapter.read = async (p) => { if (/digest-/.test(p)) throw new Error("EACCES"); return read(p); };
  });
  const el = card(view);
  assert.ok(el.texts().some((x) => /^Two waits: digest could not be read: EACCES/.test(x)));
  assert.ok(el.texts().includes("rows 0") && el.texts().includes("night 0"));
});

t("all three empty says nothing waits on you with the time", async () => {
  const { view } = await open({ project: "empty" });
  const el = card(view);
  assert.ok(el.texts().some((x) => /^nothing waits on you · checked \d\d:\d\d$/.test(x)), JSON.stringify(el.texts()));
  assert.ok(el.texts().includes("0"));
  assert.deepStrictEqual(shown(el), [pane(el, 0)], "only the rows tab shows");
  assert.ok(el.texts().includes("Nothing to review."));
});

t("a vault with no adapter never claims that nothing waits", async () => {
  const { view } = await open({ project: "empty" }, (vault) => { delete vault.adapter; });
  const el = card(view);
  assert.ok(el.texts().some((x) => /^nothing waits in rows or pull requests · night could not be read · checked \d\d:\d\d$/.test(x)));
});

t("a tab button repaints the board with that tab showing", async () => {
  const { view } = await open({ project: "twowaits" });
  const first = card(view);
  assert.deepStrictEqual(shown(first), [pane(first, 0)]);
  assert.ok(first.button("rows 0").classes.has("is-on"));
  first.button("night 2").onclick();
  assert.strictEqual(view.waitTab, "night");
  assert.ok(view.contentEl.texts().includes(" ended red with no pull request"), "the board itself repainted");
  const again = card(view);
  assert.deepStrictEqual(shown(again), [pane(again, 2)]);
  assert.ok(again.button("night 2").classes.has("is-on") && !again.button("rows 0").classes.has("is-on"));
});

finish("waiting tests");
