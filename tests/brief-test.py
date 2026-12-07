"""`medha brief`: the single file a worker reads instead of the vault.

    python3 tests/brief-test.py
"""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "src"))

from medha import brief, board  # noqa: E402

TASK = {
    "slug": "cold-brief",
    "title": "medha brief: one file a small model can read cold",
    "status": "backlog",
    "priority": "medium",
    "type": "feature",
    "description": "Generate odd/tasks/<slug>.md with acceptance, links and the grading command.",
    "acceptance": "1. The brief starts a task alone. 2. `bash tests/run.sh` exits 0.",
    "blocked_by": ["external:trusted-publisher-registration", "other-task"],
    "trace": "",
}


class BriefTest(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = Path(self._tmp.name) / "repo"
        self.vault = self.repo / "pkm"
        self.vault.mkdir(parents=True)
        (self.repo / "odd" / "tasks").mkdir(parents=True)

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def test_the_brief_is_enough_to_start_without_the_board(self) -> None:
        path = brief.write(TASK, "medha", self.vault)
        text = path.read_text(encoding="utf-8")
        self.assertEqual(path, self.repo / "odd" / "tasks" / "cold-brief.md")
        for needed in ("What done means", TASK["acceptance"], "How it will be judged",
                       "`bash tests/run.sh`", "Context", TASK["description"]):
            self.assertIn(needed, text)
        self.assertIn("Where the board is", text)
        self.assertIn(str(self.vault / "medha" / "medha" / "project.md"), text)

    def test_regenerating_is_a_no_op(self) -> None:
        first = brief.write(TASK, "medha", self.vault).read_bytes()
        second = brief.write(TASK, "medha", self.vault).read_bytes()
        self.assertEqual(first, second, "the brief carries no timestamp and no counter")

    def test_the_command_is_quoted_but_never_inlined(self) -> None:
        text = brief.write(TASK, "medha", self.vault).read_text(encoding="utf-8")
        self.assertIn("`bash tests/run.sh`", text)
        # A file name in backticks is not a command: `project.md` appears in the acceptance of
        # more than one task and must not become the grading command.
        self.assertNotIn("decides this is `project.md`", text)
        # The internals of the grading command are not part of the brief: only its name.
        self.assertNotIn(ROOT.joinpath("tests/run.sh").read_text(encoding="utf-8")[:200], text)

    def test_world_blockers_are_named_as_facts(self) -> None:
        text = brief.write(TASK, "medha", self.vault).read_text(encoding="utf-8")
        self.assertIn("the world: trusted-publisher-registration", text)
        self.assertIn("the task `other-task`", text)

    def test_it_refuses_to_invent_the_working_folder(self) -> None:
        (self.repo / "odd").rmdir() if not any((self.repo / "odd").iterdir()) else None
        (self.repo / "odd" / "tasks").rmdir()
        (self.repo / "odd").rmdir()
        with self.assertRaises(FileNotFoundError):
            brief.write(TASK, "medha", self.vault)

    def test_the_command_line_writes_the_file(self) -> None:
        note = self.vault / "medha" / "medha" / "project.md"
        note.parent.mkdir(parents=True)
        note.write_text(
            "---\ntitle: medha\nproject: medha\nstatus: active\n---\n# medha\n\n## Tasks\n\n"
            "- [ ] #task owner::agent status::backlog priority::high type::feature slug::cold-brief\n"
            "  **Title:** brief me\n"
            "  **Acceptance:** 1. `bash tests/run.sh` exits 0.\n",
            encoding="utf-8")
        config = Path(self._tmp.name) / "config" / "medha"
        config.mkdir(parents=True)
        (config / "config.md").write_text(f"vault: {self.vault}\n", encoding="utf-8")
        result = subprocess.run(
            [sys.executable, "-m", "medha.cli", "brief", "cold-brief", "--vault", str(self.vault)],
            cwd=str(ROOT), capture_output=True, text=True,
            env={"PYTHONPATH": str(ROOT / "src"), "PATH": "/usr/bin:/bin",
                 "XDG_CONFIG_HOME": str(config.parent), "HOME": str(self._tmp.name)},
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        written = Path(result.stdout.strip())
        self.assertTrue(written.is_file())
        self.assertIn("brief me", written.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main(verbosity=2)
