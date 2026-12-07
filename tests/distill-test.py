"""The distill rules, on notes small enough to reason about.

    python3 tests/distill-test.py
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from medha import distill  # noqa: E402
from unittest import mock  # noqa: E402

NOTE = """---
date: 2026-12-0{d}
harness: {harness}
project: {project}
session: s-{d}
kind: transcript
source: fake
messages: 3
---

# {title}

## What was asked

{first}

## Files touched

{files}

## Commands run

```
{commands}
```

## Turns

- **user**: {first}
- **assistant**: {reply}
"""


def write_note(root: Path, d: int, harness: str = "hermes", project: str = "medha",
               first: str = "arregla el build", reply: str = "hecho",
               files: list[str] | None = None, commands: list[str] | None = None,
               title: str = "una sesion") -> Path:
    folder = root / "medha" / "sessions" / harness
    folder.mkdir(parents=True, exist_ok=True)
    files = files or ["/home/bis/work/app/src/main.py"]
    commands = commands or ["docker compose up -d"]
    path = folder / f"2026-12-0{d}-{title.replace(' ', '-')}.md"
    path.write_text(NOTE.format(d=d, harness=harness, project=project, title=title, first=first,
                                reply=reply, files="\n".join(f"- `{f}`" for f in files),
                                commands="\n".join(commands)), encoding="utf-8")
    return path


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.vault = Path(self.tmp.name)
        (self.vault / "medha" / "medha").mkdir(parents=True)
        (self.vault / "medha" / "medha" / "project.md").write_text(
            "---\ntitle: medha\nproject: medha\nstatus: active\n---\n# medha\n\n## Tasks\n\n",
            encoding="utf-8")

    def tearDown(self):
        self.tmp.cleanup()

    def run_distill(self, **kwargs):
        return distill.distill(self.vault, **kwargs)


class Parsing(Base):
    def test_a_transcript_note_is_read_back(self):
        path = write_note(self.vault, 1)
        note = distill.parse_note(path)
        assert note is not None
        self.assertEqual(note.harness, "hermes")
        self.assertEqual(note.files, ["/home/bis/work/app/src/main.py"])
        self.assertEqual(note.commands, ["docker compose up -d"])
        self.assertEqual(note.turns[0][0], "user")
        self.assertGreater(note.turns[0][2], 0)

    def test_a_curated_note_is_not_a_transcript(self):
        path = self.vault / "medha" / "sessions" / "hermes" / "x.md"
        path.parent.mkdir(parents=True)
        path.write_text("---\nkind: session\ndate: 2026-12-01\n---\n# x\n", encoding="utf-8")
        self.assertIsNone(distill.parse_note(path))


class Rules(Base):
    def test_spanish_todo_is_not_a_loose_end(self):
        write_note(self.vault, 1, first="vale como vea todo mi PKM es en ingles")
        report = self.run_distill()
        self.assertEqual(report["by_signal"]["loose-end"], 0)

    def test_an_explicit_todo_with_a_file_is_one(self):
        write_note(self.vault, 1, first="TODO: revisar main.py antes de publicar")
        report = self.run_distill()
        self.assertEqual(report["by_signal"]["loose-end"], 1)

    def test_a_loose_end_picked_up_later_is_dropped(self):
        write_note(self.vault, 1, first="pendiente revisar main.py")
        write_note(self.vault, 2, title="otra", first="ya esta main.py arreglado",
                   files=["/home/bis/work/app/src/main.py"])
        report = self.run_distill()
        self.assertEqual(report["by_signal"]["loose-end"], 0)

    def test_a_decision_needs_an_artifact(self):
        write_note(self.vault, 1, reply="decidimos ir con postgres")
        sin = self.run_distill()["by_signal"]["decision"]
        write_note(self.vault, 2, title="con artefacto", first="que base usamos",
                   reply="decidimos ir con `postgres:16` en vez de mysql")
        con = self.run_distill()["by_signal"]["decision"]
        self.assertEqual(sin, 0)
        self.assertGreaterEqual(con, 1)

    def test_two_harnesses_on_one_file_is_an_echo(self):
        write_note(self.vault, 1, harness="hermes")
        write_note(self.vault, 2, harness="claude-code", title="en claude")
        report = self.run_distill()
        self.assertEqual(report["by_signal"]["echo"], 1)
        self.assertEqual(report["items"][0]["signal"], "echo")

    def test_a_trivial_command_is_not_reusable(self):
        write_note(self.vault, 1, commands=["cd pkm"])
        write_note(self.vault, 2, title="otra", commands=["cd pkm"])
        self.assertEqual(self.run_distill()["by_signal"]["command"], 0)

    def test_a_real_command_in_two_sessions_is(self):
        write_note(self.vault, 1, commands=["docker compose -f infra.yml up -d"])
        write_note(self.vault, 2, title="otra", commands=["docker compose -f infra.yml up -d"])
        self.assertEqual(self.run_distill()["by_signal"]["command"], 1)

    def test_every_rule_marks_its_evidence(self):
        write_note(self.vault, 1, first="TODO: revisar main.py")
        report = self.run_distill()
        for item in report["items"]:
            self.assertTrue(item["evidence"])
            self.assertTrue(item["evidence"][0].startswith(("hermes/", "claude-code/")))


class Queue(Base):
    def test_write_puts_the_proposal_in_the_inbox(self):
        write_note(self.vault, 1, first="TODO: revisar main.py")
        report = self.run_distill(write=True)
        self.assertEqual(len(report["written"]), 1)
        path = self.vault / "medha" / report["written"][0]
        text = path.read_text(encoding="utf-8")
        self.assertIn("kind: proposal", text)
        self.assertIn("proposes: task", text)
        self.assertIn("source:", text)

    def test_a_second_run_writes_nothing(self):
        write_note(self.vault, 1, first="TODO: revisar main.py")
        first = self.run_distill(write=True)
        second = self.run_distill(write=True)
        self.assertEqual(first["proposals"], 1)
        self.assertEqual(second["proposals"], 0)

    def test_accept_closes_the_proposal_and_creates_the_task(self):
        write_note(self.vault, 1, first="TODO: revisar main.py")
        report = self.run_distill(write=True)
        proposal_id = report["items"][0]["id"]
        with mock.patch.object(distill.board, "vault_root", return_value=self.vault):
            result = distill.close(self.vault, proposal_id, "accept", project="medha")
        self.assertEqual(result["action"], "accept")
        self.assertEqual(result["proposes"], "task")
        board = (self.vault / "medha" / "medha" / "project.md").read_text(encoding="utf-8")
        self.assertIn("#task", board)
        self.assertEqual(self.run_distill()["proposals"], 0)  # decided, not re-proposed

    def test_drop_is_remembered(self):
        write_note(self.vault, 1, first="TODO: revisar main.py")
        report = self.run_distill(write=True)
        with mock.patch.object(distill.board, "vault_root", return_value=self.vault):
            distill.close(self.vault, report["items"][0]["id"], "drop")
        self.assertEqual(self.run_distill()["proposals"], 0)

    def test_closing_an_unknown_id_is_an_error(self):
        with mock.patch.object(distill.board, "vault_root", return_value=self.vault):
            with self.assertRaises(Exception):
                distill.close(self.vault, "deadbeef00", "accept")


if __name__ == "__main__":
    unittest.main(verbosity=2)
