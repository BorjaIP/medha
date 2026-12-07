"""`medha status` on a vault that has a harvest folder, and on one that is actually broken.

    python3 tests/status-test.py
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

from medha import board  # noqa: E402


def board_note(root: Path, slug: str, extra_task: str = "") -> None:
    folder = root / "medha" / slug
    folder.mkdir(parents=True, exist_ok=True)
    body = f"---\ntitle: {slug}\nproject: {slug}\nstatus: active\n---\n# {slug}\n\n## Tasks\n"
    body += f"- [ ] #task owner::agent status::backlog priority::low type::fix slug::{slug}-one\n"
    body += extra_task
    (folder / "project.md").write_text(body, encoding="utf-8")


def run_status(vault: Path) -> subprocess.CompletedProcess:
    """Run the command as a user would, with a config that owns exactly this vault."""
    config = vault.parent / "config"
    (config / "medha").mkdir(parents=True, exist_ok=True)
    (config / "medha" / "config.md").write_text(f"vault: {vault}\n", encoding="utf-8")
    return subprocess.run(
        [sys.executable, "-m", "medha.cli", "status", "--vault", str(vault)],
        cwd=str(ROOT), capture_output=True, text=True,
        env={"PYTHONPATH": str(ROOT / "src"), "PATH": "/usr/bin:/bin",
             "XDG_CONFIG_HOME": str(config), "HOME": str(vault.parent)},
    )


class StatusTest(unittest.TestCase):
    def setUp(self) -> None:
        # The report reads the config too when it is asked for a vault, so each test gets
        # its own config directory and its own vault.
        self._home = tempfile.mkdtemp()
        self._old = os.environ.get("XDG_CONFIG_HOME")
        os.environ["HOME"] = self._home
        os.environ["XDG_CONFIG_HOME"] = os.path.join(self._home, ".config")

    def tearDown(self) -> None:
        if self._old is None:
            os.environ.pop("XDG_CONFIG_HOME", None)
        else:
            os.environ["XDG_CONFIG_HOME"] = self._old

    def allow(self, vault: Path) -> None:
        config = vault.parent / "config" / "medha"
        config.mkdir(parents=True, exist_ok=True)
        (config / "config.md").write_text(f"vault: {vault}\n", encoding="utf-8")
        os.environ["XDG_CONFIG_HOME"] = str(vault.parent / "config")

    def test_a_harvest_folder_is_not_a_broken_project(self) -> None:
        """`sessions/` is where harvest writes. It is not a project and must not fail the run."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            board_note(root, "atlas")
            self.allow(root)
            (root / "medha" / "sessions" / "hermes").mkdir(parents=True)
            (root / "medha" / "sessions" / "hermes" / "2026-12-07-x.md").write_text("# run\n", encoding="utf-8")

            report = board.status_report(root)
            self.assertEqual(report["problems"], [], "a harvest folder is not a problem")
            self.assertIn("sessions", report["not_a_project"])
            self.assertTrue(report["ok"])

            result = run_status(root)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("not a project: sessions", result.stdout)

    def test_a_folder_with_notes_and_no_board_still_fails(self) -> None:
        """Losing a project.md is the mistake the check exists for: notes/ with no board."""
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            board_note(root, "atlas")
            self.allow(root)
            orphan = root / "medha" / "orphan"
            (orphan / "notes").mkdir(parents=True)

            report = board.status_report(root)
            self.assertFalse(report["ok"])
            self.assertTrue(any("orphan" in p and "no project.md" in p for p in report["problems"]))

            result = run_status(root)
            self.assertEqual(result.returncode, 1, "a real inconsistency must still exit 1")
            self.assertIn("problem: orphan", result.stderr)

    def test_an_invalid_status_still_fails(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            board_note(root, "atlas",
                       "- [ ] #task owner::agent status::someday priority::low type::fix slug::atlas-two\n")
            self.allow(root)

            report = board.status_report(root)
            self.assertFalse(report["ok"])
            self.assertEqual(run_status(root).returncode, 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
