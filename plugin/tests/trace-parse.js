"use strict";
const assert = require("assert");
const { BoardView, parseProject, summarize } = require("../main.js");
const { t, finish } = require("../../tests/plugin-harness");

function project(...runs) {
  const text = runs.map((run, i) =>
    "- [ ] #task status::in-progress slug::task-" + i + "\n  **Run:** " + run
  ).join("\n\n");
  return parseProject(text, "demo", "demo/project.md");
}

function rendered(task, cls) {
  const texts = [];
  function element(opts = {}) {
    if (opts.cls === cls) texts.push(opts.text);
    return { createDiv: element, createSpan: element, createEl: (_, options) => element(options), appendText() {} };
  }
  const view = Object.create(BoardView.prototype);
  view.expanded = new Set();
  view.taskRow(element(), task, false);
  return texts;
}

t("text, linked and bare PR traces render the same number", () => {
  const url = "https://github.com/example/demo/pull/42";
  for (const trace of ["PR #42", "[review](" + url + ")", url]) {
    const [task] = project("harness:codex\n  **Trace:** commit abc123 · " + trace).tasks;
    assert.deepStrictEqual(task.trace.commits, ["abc123"]);
    assert.deepStrictEqual(rendered(task, "medha-pr"), ["#42"], trace);
  }
  const [issue] = project("harness:codex\n  **Trace:** issue #42").tasks;
  assert.deepStrictEqual(rendered(issue, "medha-pr"), []);
});

t("harness spellings render the same label and group without agents", () => {
  const p = project("harness:codex", "harness codex:model-a", "harness hermes:model-b");
  assert.deepStrictEqual(p.tasks.map(task => rendered(task, "medha-chip is-agent")), [["codex"], ["codex"], ["hermes"]]);
  assert.deepStrictEqual(summarize([p]).agents, ["codex", "hermes"]);
});

t("harness labels override a shared agent but agent-only runs remain visible", () => {
  const p = project("agent worker · harness:codex", "agent worker · harness hermes:model", "agent legacy");
  assert.strictEqual(p.tasks[0].run.agent, "worker");
  assert.deepStrictEqual(summarize([p]).agents, ["codex", "hermes", "legacy"]);
});

t("commit ranges, backticked, linked and merged hashes are all commits", () => {
  const url = "https://github.com/example/demo/commit/abc1234";
  for (const [trace, commits, fact] of [
    ["commits abc1234..def5678 · diffstat", ["abc1234..def5678"], "commits abc1234..def5678"],
    ["commit `abc1234`", ["abc1234"], "1 commits"],
    ["commits `abc1234`, `def5678`", ["abc1234", "def5678"], "2 commits"],
    ["commit [abc1234](" + url + ")", ["abc1234"], "1 commits"],
    ["commit [`abc1234`](" + url + ") (main)", ["abc1234"], "1 commits"],
    ["PR #287 merged as 3f2a9b1", ["3f2a9b1"], "1 commits"],
    ["commit 3f2a9b1 · merged as 3f2a9b1", ["3f2a9b1"], "1 commits"],
    ["commit added later", [], ""],
  ]) {
    const [task] = project("harness:codex\n  **Trace:** " + trace).tasks;
    assert.deepStrictEqual(task.trace.commits, commits, trace);
    const facts = rendered(task, "medha-facts").join("");
    assert.ok(fact ? facts.includes(fact) : !facts.includes("commit"), trace + " -> " + facts);
  }
  assert.strictEqual(project("harness:codex\n  **Trace:** PR #287 merged as 3f2a9b1").tasks[0].trace.pr, "287");
});

t("every pull request renders once and pr stays the first", () => {
  const url = "https://github.com/example/demo/pull/";
  const [task] = project("harness:codex\n  **Trace:** [one](" + url + "7) · " + url + "9 · PR #7 · issue #42 · DP-123").tasks;
  assert.deepStrictEqual(task.trace.prs, ["7", "9"]);
  assert.strictEqual(task.trace.pr, "7");
  assert.deepStrictEqual(rendered(task, "medha-pr"), ["#7 #9"]);
  assert.ok(rendered(task, "medha-facts")[0].includes("PR #7, #9"));
  assert.deepStrictEqual(project("harness:codex\n  **Trace:** issue #42 · DP-123").tasks[0].trace.prs, []);
});

finish("plugin trace and harness");
