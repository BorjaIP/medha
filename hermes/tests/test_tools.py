#!/usr/bin/env python3
"""Tests for the Medha Hermes plugin. Standard library only, no pytest:

    python3 hermes/tests/test_tools.py

They build a throwaway vault from ``tests/fixtures/plugin/project.md`` and drive the same
JSON handlers Hermes calls, plus the board functions directly for the error paths.
"""

from __future__ import annotations

import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

PLUGIN_DIR = Path(__file__).resolve().parent.parent
REPO = PLUGIN_DIR.parent
FIXTURE = REPO / "tests" / "fixtures" / "plugin" / "project.md"

failures: list[str] = []


def check(label: str, condition: bool, detail: str = "") -> None:
    if condition:
        print(f"ok   {label}")
        return
    print(f"FAIL {label}" + (f": {detail}" if detail else ""))
    failures.append(label)


def load_plugin():
    """Import the package the way the Hermes loader does: by path, under a private name."""
    spec = importlib.util.spec_from_file_location(
        "medha_hermes_plugin", PLUGIN_DIR / "__init__.py",
        submodule_search_locations=[str(PLUGIN_DIR)])
    if spec is None or spec.loader is None:
        raise RuntimeError(f"cannot import the plugin from {PLUGIN_DIR}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


class RecordingContext:
    """Minimal stand-in for the plugin context: records what register() registers."""

    def __init__(self):
        self.tools: list[str] = []

    def register_tool(self, name, *args, **kwargs):
        self.tools.append(name)


def make_vault(root: Path) -> Path:
    """A vault with one project copied from the shared fixture, and nothing else."""
    vault = root / "vault"
    project = vault / "medha" / "atlas"
    project.mkdir(parents=True)
    shutil.copyfile(FIXTURE, project / "project.md")
    config = root / "config" / "medha" / "config.md"
    config.parent.mkdir(parents=True)
    config.write_text(f"---\nvault: {vault}\ndelivery:\n---\n", encoding="utf-8")
    os.environ["XDG_CONFIG_HOME"] = str(root / "config")
    return vault


def call(handler, **args) -> dict:
    payload = json.loads(handler(args))
    return payload


def main() -> int:
    plugin = load_plugin()
    board = plugin.board

    ctx = RecordingContext()
    plugin.register(ctx)
    declared = ["medha_add", "medha_done", "medha_list", "medha_ready", "medha_review",
                "medha_start", "medha_status"]
    check("register() declares every tool it names", sorted(ctx.tools) == declared, str(ctx.tools))

    # A tool that exists as a handler and as a line in provides_tools but not in the
    # registration table is invisible to the agent, and nothing else in the suite can
    # see it: this is how medha_ready shipped in 0.5.0 without ever being callable.
    yaml_text = (Path(plugin.__file__).parent / "plugin.yaml").read_text()
    provided = sorted(
        line.strip().strip("- ").split(":")[0].strip()
        for line in yaml_text.splitlines()
        if line.strip().startswith("- name:") or line.strip().startswith("- medha_")
    )
    check("provides_tools names exactly the registered tools", provided == declared, str(provided))
    check("every provided tool has a handler",
          all(name in plugin._HANDLERS for name in provided),
          str(sorted(plugin._HANDLERS)))

    with tempfile.TemporaryDirectory(prefix="medha-plugin-test-") as tmp:
        vault = make_vault(Path(tmp))
        note = vault / "medha" / "atlas" / "project.md"

        # ── status matches the fixture ───────────────────────────────────────
        report = call(plugin.handle_status)["result"]
        check("status counts match the fixture",
              report["counts"] == {"backlog": 1, "in-progress": 4, "review": 4,
                                   "done": 2, "blocked": 3}, str(report["counts"]))
        check("status totals 14 tasks", report["total"] == 14, str(report["total"]))
        check("status reports the project and its project-level status",
              [(p["project"], p["status"]) for p in report["projects"]] == [("atlas", "active")],
              str(report["projects"]))
        check("status lists the project without notes/",
              report["projects_without_notes"] == ["atlas"],
              str(report["projects_without_notes"]))
        check("status finds no stale logs", report["stale_logs"] == [], str(report["stale_logs"]))

        # ── add, then list ──────────────────────────────────────────────────
        before = len(call(plugin.handle_list)["result"])
        added = call(plugin.handle_add, project="atlas", title="Add a CSV export",
                     description="Export the board as CSV.",
                     acceptance="the file opens in a spreadsheet")
        check("add succeeds", added.get("ok") is True, str(added))
        check("add derives a kebab-case slug", added["result"]["slug"] == "add-a-csv-export",
              str(added["result"]))

        text = note.read_text(encoding="utf-8")
        expected_line = ("- [ ] #task owner::agent status::backlog priority::medium "
                         "type::chore slug::add-a-csv-export")
        check("add writes a well-formed task line", expected_line in text)
        check("add writes the title and acceptance blocks",
              "  **Title:** Add a CSV export" in text
              and "  **Acceptance:** the file opens in a spreadsheet" in text)

        listed = call(plugin.handle_list, project="atlas")["result"]
        check("list has one more task", len(listed) == before + 1, f"{before} -> {len(listed)}")
        entry = next((t for t in listed if t["slug"] == "add-a-csv-export"), None)
        check("list returns the new task", entry is not None and set(entry) == {
            "project", "slug", "status", "priority", "title"}, str(entry))
        check("the new task starts in backlog",
              entry is not None and entry["status"] == "backlog", str(entry))
        check("list filters by status",
              all(t["status"] == "review" for t in call(plugin.handle_list, status="review")["result"]))

        duplicate = call(plugin.handle_add, project="atlas", title="Again",
                         slug="add-a-csv-export")
        check("add refuses a duplicate slug", duplicate.get("ok") is False
              and "already exists" in duplicate["error"], str(duplicate))

        # ── close it ────────────────────────────────────────────────────────
        # `done` has one rule set, the one of medha-review.sh --accept: a backlog task is not
        # closed by anyone, whatever trace they bring, and the note is left as it was.
        before_refusal = note.read_text(encoding="utf-8")
        early = call(plugin.handle_done, project="atlas", slug="add-a-csv-export",
                     trace="commit 18dbffe", lesson="a lesson")
        check("done refuses a task that is not in review",
              early.get("ok") is False and "not in review" in early["error"]
              and note.read_text(encoding="utf-8") == before_refusal, str(early))
        note.write_text(before_refusal.replace(
            expected_line, expected_line.replace("status::backlog", "status::review")),
            encoding="utf-8")
        reviewed = note.read_text(encoding="utf-8")
        no_lesson = call(plugin.handle_done, project="atlas", slug="add-a-csv-export",
                         trace="commit 18dbffe")
        check("done refuses a close without a lesson and puts the note back",
              no_lesson.get("ok") is False and "lesson" in no_lesson["error"]
              and note.read_text(encoding="utf-8") == reviewed, str(no_lesson))
        title_lesson = call(plugin.handle_done, project="atlas", slug="add-a-csv-export",
                            trace="commit 18dbffe", lesson="Add a CSV export!")
        check("done refuses a lesson that restates the title",
              title_lesson.get("ok") is False and "restates the title" in title_lesson["error"]
              and note.read_text(encoding="utf-8") == reviewed, str(title_lesson))
        expected_line = expected_line.replace("status::backlog", "status::review")
        closed = call(plugin.handle_done, project="atlas", slug="add-a-csv-export",
                      trace="commit 18dbffe · tests/run.sh passed",
                      lesson="export from the list view, not the detail page",
                      run="started 2026-12-01 10:00 · ended 2026-12-01 10:40 · repo /demo/atlas")
        check("done succeeds", closed.get("ok") is True and closed["result"]["changed"] is True,
              str(closed))
        text = note.read_text(encoding="utf-8")
        done_line = expected_line.replace("- [ ]", "- [x]").replace("status::review",
                                                                    "status::done")
        check("done flips the checkbox and the status", done_line in text)
        lessons = (note.parent / "notes" / "lessons.md").read_text(encoding="utf-8")
        check("done records the lesson and links it from the Trace",
              "`add-a-csv-export` · export from the list view" in lessons
              and "lesson: [[notes/lessons#add-a-csv-export]]" in text, lessons)
        month_log = "".join(f.read_text(encoding="utf-8") for f in (note.parent / "logs").glob("*.md"))
        check("done is logged", " · done · add-a-csv-export" in month_log, month_log)
        check("done writes the Trace and the Run blocks",
              "  **Trace:** commit 18dbffe · tests/run.sh passed" in text
              and "  **Run:** started 2026-12-01 10:00" in text)
        check("Run precedes Trace in the block",
              text.index("**Run:** started") < text.index("**Trace:** commit 18dbffe"))
        after = call(plugin.handle_list, project="atlas", status="done")["result"]
        check("the closed task is listed as done",
              [t["slug"] for t in after].count("add-a-csv-export") == 1, str(after))
        again = call(plugin.handle_done, project="atlas", slug="add-a-csv-export",
                     trace="commit 18dbffe · tests/run.sh passed")
        check("done is idempotent", again.get("ok") is True
              and again["result"]["changed"] is False, str(again))

        counts = call(plugin.handle_status)["result"]["counts"]
        check("status counts follow the add and the close",
              counts["done"] == 3 and counts["backlog"] == 1, str(counts))

        # ── the error paths ─────────────────────────────────────────────────
        missing = call(plugin.handle_list, project="nope")
        check("a missing project is an error", missing.get("ok") is False, str(missing))
        check("the missing-project error names the vault and the projects it has",
              "nope" in missing["error"] and "atlas" in missing["error"], missing["error"])
        try:
            board.add_task("nope", "Anything")
        except board.MedhaError as exc:
            check("add to a missing project raises MedhaError", "not found" in str(exc), str(exc))
        else:
            check("add to a missing project raises MedhaError", False, "no exception")

        try:
            board.add_task("atlas", "Bad slug", slug="Not_A_Slug")
        except board.MedhaError as exc:
            check("a non-kebab slug is refused", "kebab-case" in str(exc), str(exc))
        else:
            check("a non-kebab slug is refused", False, "no exception")

        try:
            board.done_task("atlas", "no-such-task", "commit abc1234")
        except board.MedhaError as exc:
            check("closing an unknown slug lists the ones that exist",
                  "not found" in str(exc) and "reminders" in str(exc), str(exc))
        else:
            check("closing an unknown slug lists the ones that exist", False, "no exception")

    # A long title must not be cut mid-word: the slug is read by humans.
    long_slug = board._slugify("A vault argument, so one agent can work on two vaults")
    check("a long title is cut at a word, not mid-word",
          len(long_slug) <= 48 and not long_slug.endswith("-")
          and long_slug in "a-vault-argument-so-one-agent-can-work-on-two-vaults",
          long_slug)

    # ── a vault argument: one session, two vaults ──────────────────────────
    note.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(FIXTURE, note)  # an earlier case may have removed the project
    other = Path(tmp) / "other"
    (other / "medha" / "atlas").mkdir(parents=True)
    shutil.copyfile(FIXTURE, other / "medha" / "atlas" / "project.md")
    added = call(plugin.handle_add, project="atlas", title="written in the other vault",
                 priority="low", type="chore", vault=str(other))
    check("a vault the owner did not allow is refused", added.get("ok") is False, str(added))
    check("the refused vault got nothing",
          "written in the other vault" not in (other / "medha" / "atlas" / "project.md").read_text(encoding="utf-8"),
          "written anyway")

    # The owner allows it by listing it: then the same call goes through, and the lock
    # follows the vault that was actually used.
    cfg = Path(os.environ["XDG_CONFIG_HOME"]) / "medha" / "config.md"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    cfg.write_text(f"---\nvault: {note.parents[2]}\nvaults:\n  - {other}\ndelivery:\n---\n",
                   encoding="utf-8")
    added = call(plugin.handle_add, project="atlas", title="written in the other vault",
                 priority="low", type="chore", vault=str(other))
    check("a vault listed under vaults: is accepted", added.get("ok") is True, str(added))
    check("the other vault got the task",
          "written in the other vault" in (other / "medha" / "atlas" / "project.md").read_text(encoding="utf-8"),
          "not written")
    check("the default vault is untouched",
          "written in the other vault" not in note.read_text(encoding="utf-8"), "leaked")
    check("the lock follows the vault that was used",
          board.lock_path(other) != board.lock_path(note.parents[2]), "same lock")
    check("a vault that does not exist is refused",
          call(plugin.handle_list, project="atlas", vault=str(Path(tmp) / "nope")).get("ok") is False,
          "accepted a missing vault")

    # ── a task is in-progress while it is being worked on ──────────────────
    # earlier cases close tasks, delete the project folder and remove the config:
    # restore both so this case starts from the fixture and not from their litter.
    note.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(FIXTURE, note)
    cfg_dir = Path(os.environ["XDG_CONFIG_HOME"]) / "medha"
    cfg_dir.mkdir(parents=True, exist_ok=True)
    (cfg_dir / "config.md").write_text(
        f"---\nvault: {note.parents[2]}\ndelivery:\n---\n", encoding="utf-8")
    started = call(plugin.handle_start, **{"project": "atlas", "slug": "reminders",
                                         "run": "started 2026-12-01 09:00 · repo someone/atlas"})
    check("start reports in-progress", started["result"]["status"] == "in-progress",
          repr(started.get("result")))
    tasks = board.list_tasks(project="atlas", status="in-progress")
    check("start moves the task into in-progress",
          "reminders" in [t["slug"] for t in tasks], str([t["slug"] for t in tasks]))
    check("start stamps the Run line", "started 2026-12-01 09:00" in
          note.read_text(encoding="utf-8"), "no run line")
    check("start is idempotent",
          call(plugin.handle_start, **{"project": "atlas", "slug": "reminders"})["result"]["changed"] is False,
          "second start changed the file")
    refused = call(plugin.handle_start, **{"project": "atlas", "slug": "login-timeout"})
    check("a done task cannot be started",
          refused.get("ok") is False and "already done" in refused.get("error", ""), str(refused))

    # The board is scoped by repository, not by absolute path: the same vault is
    # read from Arch and from Lilith, where the clone lives elsewhere.
    note.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(FIXTURE, note)
    project = board.project_for_repo("someone/atlas")
    check("a project is found by its repo slug", project == "atlas", repr(project))
    tasks = board.list_tasks(repo="someone/atlas", status="backlog")
    check("listing by repo returns that project's tasks", len(tasks) > 0, str(len(tasks)))
    try:
        board.list_tasks(repo="someone/elsewhere")
        check("an unknown repo is refused", False, "no exception")
    except board.MedhaError as err:
        check("an unknown repo is refused", "declares repo" in str(err), str(err))
    check("repo_of returns a slug for a real repository", board.repo_of(str(REPO)) == "BorjaIP/medha",
          repr(board.repo_of(str(REPO))))
    check("repo_of returns nothing for a plain directory", board.repo_of(str(Path(tmp))) == "",
          repr(board.repo_of(str(Path(tmp)))))

    # ── Dependencies ─────────────────────────────────────────────────────────
    # A task whose blocker is open is not ready and cannot start. A blocker in review with a
    # passing receipt does satisfy the edge, which is what keeps an unattended night from
    # deadlocking on a state only a human is allowed to write.
    note.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(FIXTURE, note)

    def add(slug, title):
        return call(plugin.handle_add, project="atlas", title=title, slug=slug,
                    priority="high", type="feature")

    add("dep-first", "the blocker")
    add("dep-second", "the blocked one")
    text = note.read_text(encoding="utf-8")
    text = text.replace("slug::dep-second", "slug::dep-second blocked_by::dep-first")
    # This case is about dependencies. The fixture already holds four tasks in review and
    # the blocker becomes the fifth, so the review cap (5 by default) is raised out of
    # the way here; the cap has its own case below.
    text = text.replace("status: active\n", "status: active\nreview_wip_cap: 9\n", 1)
    note.write_text(text, encoding="utf-8")

    ready = json.loads(plugin.handle_ready({"project": "atlas"}))["result"]
    ready_slugs = [task["slug"] for task in ready]
    check("the blocked task is not ready", "dep-second" not in ready_slugs, str(ready_slugs))
    check("its blocker is ready", "dep-first" in ready_slugs, str(ready_slugs))

    refused = call(plugin.handle_start, project="atlas", slug="dep-second")
    check("starting a blocked task is refused", refused.get("ok") is False, str(refused))
    check("the refusal names the blocker", "dep-first" in refused.get("error", ""), str(refused))

    # A reviewer's pass on the blocker is enough for the graph to advance.
    text = note.read_text(encoding="utf-8").replace(
        "status::backlog priority::high type::feature slug::dep-first",
        "status::review priority::high type::feature slug::dep-first")
    text = text.replace("**Title:** the blocker",
                        "**Title:** the blocker\n  **Run:** started 2026-12-05 22:00 · ended 2026-12-05 22:10 · outcome passed")
    note.write_text(text, encoding="utf-8")
    ready = json.loads(plugin.handle_ready({"project": "atlas"}))["result"]
    check("a reviewed blocker with a passing receipt unblocks its child",
          "dep-second" in [task["slug"] for task in ready], str([t["slug"] for t in ready]))

    started = call(plugin.handle_start, project="atlas", slug="dep-second")
    check("the child starts once the blocker is reviewed", started.get("ok") is True, str(started))

    # ── The review queue ─────────────────────────────────────────────────────
    # What is waiting on the person, what closing it would cost, and the two things the
    # tool must never do for an agent: close on nothing, or close on a red verdict.
    repos = Path(tmp) / "repos"
    os.environ["MEDHA_REPOS"] = str(repos)  # `repo: someone/atlas` is looked up here
    work = repos / "atlas"
    (work / "docs").mkdir(parents=True)

    def git(*args: str) -> str:
        done = subprocess.run(
            ["git", "-C", str(work), "-c", "user.email=test@example.com", "-c", "user.name=test",
             *args], check=True, capture_output=True, text=True)
        return done.stdout.strip()

    git("init", "-q")
    (work / "a.txt").write_text("one\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-qm", "base")
    base = git("rev-parse", "--short", "HEAD")
    git("update-ref", "refs/remotes/origin/main", "HEAD")
    git("checkout", "-q", "-b", "docs/more")
    (work / "docs" / "guide.md").write_text("guide\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-qm", "docs only")
    head = git("rev-parse", "--short", "HEAD")

    note.parent.mkdir(parents=True, exist_ok=True)
    note.write_text(f"""---
title: atlas
project: atlas
status: active
repo: someone/atlas
---

# atlas

## Tasks

- [ ] #task owner::agent status::review priority::high type::feature slug::rv-docs
  **Title:** docs only, verified on the head
  **Run:** verified 2026-12-07 09:00 · outcome passed · sha:{head}
  **Trace:** commit {head}
- [ ] #task owner::agent status::review priority::high type::feature slug::rv-landed
  **Title:** already on main
  **Trace:** commit {base}
- [ ] #task owner::agent status::review priority::high type::feature slug::rv-unmerged
  **Title:** not on main
  **Trace:** commit {head}
- [ ] #task owner::agent status::review priority::high type::fix slug::rv-failed
  **Title:** red on the head
  **Run:** verified 2026-12-07 09:00 · outcome failed · sha:{head}
  **Trace:** commit {head}
- [ ] #task owner::agent status::review priority::low type::chore slug::rv-no-trace
  **Title:** nothing to close on
- [ ] #task owner::agent status::review priority::low type::chore slug::rv-late
  **Title:** verified, then the branch moved
  **Run:** verified 2026-12-07 09:00 · outcome passed · sha:{head}
  **Trace:** commit {head}
- [ ] #task owner::agent status::backlog priority::low type::chore slug::rv-backlog
  **Title:** not started
""", encoding="utf-8")

    def status_of(slug: str) -> str:
        return next(t["status"] for t in board.list_tasks(project="atlas") if t["slug"] == slug)

    queue = call(plugin.handle_review, action="list", project="atlas")
    classes = {t["slug"]: t["class"] for t in queue.get("result", [])}
    check("review lists the queue with a class for each task",
          classes == {"rv-docs": "reversible", "rv-landed": "merged", "rv-unmerged": "inspect",
                      "rv-failed": "inspect", "rv-no-trace": "inspect", "rv-late": "reversible"},
          str(queue))
    check("outcome failed never classifies as reversible", classes.get("rv-failed") == "inspect",
          str(classes))
    check("nothing is stale while the head is the commit that was verified",
          not any(t["stale"] for t in queue.get("result", [])), str(queue))

    before = note.read_text(encoding="utf-8")
    waiting = board.list_tasks(project="atlas", waiting_on="me")
    check("waiting_on=me returns every task in review, the agent's included",
          sorted(t["slug"] for t in waiting) == sorted(classes)
          and all(t["owner"] == "agent" for t in waiting), str(waiting))
    check("waiting_on is a projection: nothing is written",
          note.read_text(encoding="utf-8") == before, "the note changed")

    refused = call(plugin.handle_review, action="accept", project="atlas", slugs=["rv-no-trace"])
    check("review refuses to accept a task with no Trace",
          refused.get("ok") is False and "Trace" in refused.get("error", "")
          and status_of("rv-no-trace") == "review", str(refused))
    refused = call(plugin.handle_review, action="accept", project="atlas", slugs=["rv-failed"])
    check("review refuses to accept outcome failed",
          refused.get("ok") is False and "does not match the head" in refused.get("error", "")
          and status_of("rv-failed") == "review", str(refused))
    forced = call(plugin.handle_review, action="accept", project="atlas", slugs=["rv-failed"],
                  force=True, lesson="a red verdict was closed on purpose")
    check("force=True closes it, because the person said so",
          forced.get("ok") is True and status_of("rv-failed") == "done", str(forced))

    plan = call(plugin.handle_review, action="accept_merged", project="atlas")
    check("accept_merged without yes is a plan and writes nothing",
          plan.get("ok") is True and plan["result"]["merged"] == ["rv-landed"]
          and plan["result"]["written"] is False and status_of("rv-landed") == "review", str(plan))
    proven = board.accept("atlas", ["rv-unmerged"], only_merged=True)
    check("an unmerged commit is never accepted as merged",
          proven["closed"] == [] and proven["refused"][0]["code"] == 6
          and status_of("rv-unmerged") == "review", str(proven))
    merged = call(plugin.handle_review, action="accept_merged", project="atlas", yes=True,
                   lesson="landed work is closed once")
    check("accept_merged with yes closes what is on origin/main and nothing else",
          merged.get("ok") is True and merged["result"]["closed"] == ["rv-landed"]
          and status_of("rv-landed") == "done" and status_of("rv-unmerged") == "review", str(merged))

    bare = board.accept("atlas", ["rv-docs"])
    check("accept refuses a close that has no lesson, and writes nothing",
          bare["closed"] == [] and bare["refused"][0]["code"] == 9
          and status_of("rv-docs") == "review", str(bare))

    locks: list[int] = []
    real_lock = board.vault_lock

    def counting_lock(*args, **kwargs):
        locks.append(1)
        return real_lock(*args, **kwargs)

    board.vault_lock = counting_lock
    try:
        both = board.accept("atlas", ["rv-docs", "rv-unmerged"], lesson="one sentence per close")
    finally:
        board.vault_lock = real_lock
    check("two slugs close under one lock",
          both["closed"] == ["rv-docs", "rv-unmerged"] and len(locks) == 1
          and status_of("rv-docs") == "done" and status_of("rv-unmerged") == "done",
          f"{both} locks={len(locks)}")
    closed_text = note.read_text(encoding="utf-8")
    log_text = "".join(f.read_text(encoding="utf-8") for f in (note.parent / "logs").glob("*.md"))
    again = board.accept("atlas", ["rv-docs", "rv-unmerged"], lesson="one sentence per close")
    log_again = "".join(f.read_text(encoding="utf-8") for f in (note.parent / "logs").glob("*.md"))
    check("a second accept is idempotent",
          again["closed"] == [] and again["already_done"] == ["rv-docs", "rv-unmerged"]
          and again["refused"] == [] and note.read_text(encoding="utf-8") == closed_text,
          str(again))
    check("each close is logged once, and never again",
          log_again == log_text and log_text.count(" · done · rv-docs\n") == 1, log_again)

    # The branch moves after the verdict: the pass is about other code now.
    (work / "docs" / "guide.md").write_text("guide, longer\n", encoding="utf-8")
    git("add", "-A")
    git("commit", "-qm", "after the verdict")
    late = next(t for t in board.review_tasks(project="atlas") if t["slug"] == "rv-late")
    check("a new commit after the verdict makes it stale, and inspect",
          late["stale"] is True and late["class"] == "inspect", str(late))
    refused = call(plugin.handle_review, action="accept", project="atlas", slugs=["rv-late"])
    check("a stale verdict is refused without force",
          refused.get("ok") is False and refused["result"]["refused"][0]["code"] == 6
          and status_of("rv-late") == "review", str(refused))
    back = call(plugin.handle_review, action="back", project="atlas", slugs=["rv-late"],
                reason="verify it again on the new head")
    check("back returns the task to in-progress and records why",
          back.get("ok") is True and status_of("rv-late") == "in-progress"
          and "· back: verify it again on the new head" in note.read_text(encoding="utf-8"),
          str(back))
    check("an unknown action is an error, not a guess",
          call(plugin.handle_review, action="approve", project="atlas").get("ok") is False, "accepted")

    # ── The review cap ───────────────────────────────────────────────────────
    # Five tasks waiting on a person: an agent's sixth does not start, a person's does,
    # and an override is a decision that is written down.
    review_block = "".join(
        f"- [ ] #task owner::agent status::review priority::low type::chore slug::cap-{n}\n"
        f"  **Title:** in review {n}\n  **Trace:** commit abc1234\n" for n in range(1, 6))
    note.write_text(
        "---\ntitle: atlas\nproject: atlas\nstatus: active\n---\n\n# atlas\n\n## Tasks\n\n"
        + review_block
        + "- [ ] #task owner::agent status::backlog priority::high type::feature slug::cap-sixth\n"
          "  **Title:** sixth\n"
          "- [ ] #task owner::agent status::backlog priority::high type::feature slug::cap-seventh\n"
          "  **Title:** seventh\n"
          "- [ ] #task owner::me status::backlog priority::high type::chore slug::cap-mine\n"
          "  **Title:** mine\n", encoding="utf-8")
    shutil.rmtree(note.parent / "logs", ignore_errors=True)
    capped_text = note.read_text(encoding="utf-8")
    try:
        board.start_task("atlas", "cap-sixth")
        check("with five in review a sixth agent task is refused", False, "it started")
    except board.MedhaError as exc:
        check("with five in review a sixth agent task is refused",
              getattr(exc, "code", None) == 7 and "cap-1, cap-2, cap-3, cap-4, cap-5" in str(exc)
              and "medha-review.sh atlas" in str(exc), str(exc))
    check("the refused start changes nothing",
          note.read_text(encoding="utf-8") == capped_text and not (note.parent / "logs").exists(),
          "the note or the log changed")
    refused = call(plugin.handle_start, project="atlas", slug="cap-sixth")
    check("the Hermes tool reports the cap instead of starting",
          refused.get("ok") is False and "in review" in refused.get("error", ""), str(refused))
    mine = board.start_task("atlas", "cap-mine")
    check("a human task is never capped", mine["status"] == "in-progress" and mine["changed"],
          str(mine))
    os.environ["MDN_NOW"] = "2026-12-07 10:00"
    try:
        started = board.start_task("atlas", "cap-sixth", override_wip="hotfix")
    finally:
        del os.environ["MDN_NOW"]
    month_log = note.parent / "logs" / "2026-12.md"
    check("override_wip starts the task and logs the reason",
          started["status"] == "in-progress" and month_log.is_file()
          and "- override-wip: cap-sixth · hotfix · 2026-12-07\n" in month_log.read_text(encoding="utf-8"),
          month_log.read_text(encoding="utf-8") if month_log.is_file() else "no log")
    note.write_text(note.read_text(encoding="utf-8").replace(
        "status: active\n", "status: active\nreview_wip_cap: 6\n", 1), encoding="utf-8")
    raised = board.start_task("atlas", "cap-seventh")
    check("review_wip_cap in the frontmatter raises the cap",
          raised["status"] == "in-progress"
          and month_log.read_text(encoding="utf-8").count("override-wip") == 1, str(raised))

    print()
    if failures:
        print(f"{len(failures)} check(s) failed")
        return 1
    print("all checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
