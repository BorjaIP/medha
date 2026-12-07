"""The layout audit: it reports where a vault deviates, and it never moves anything.

    python3 tests/layout-test.py
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from medha import layout  # noqa: E402


def board_note(root: Path, slug: str) -> None:
    folder = root / "medha" / slug
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "project.md").write_text(
        f"---\ntitle: {slug}\nproject: {slug}\nstatus: active\n---\n# {slug}\n\n## Tasks\n",
        encoding="utf-8")


def note(path: Path, body: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(body, encoding="utf-8")


def codes(report: dict) -> list[str]:
    return [f["code"] for f in report["findings"]]


class Layout(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.vault = Path(self.tmp.name) / "vault"
        self.vault.mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def test_a_clean_vault_has_no_findings(self):
        board_note(self.vault, "medha")
        note(self.vault / "medha" / "sessions" / "hermes" / "a.md",
             "---\nkind: transcript\n---\n# a\n")
        note(self.vault / "medha" / "sessions" / "hermes" / "index.md", "# index\n")
        report = layout.audit(self.vault)
        self.assertEqual(report["findings"], [])
        self.assertEqual(report["counts"]["projects"], 1)
        self.assertEqual(report["counts"]["transcripts"], 1)

    def test_missing_root_is_a_warning_not_a_crash(self):
        report = layout.audit(self.vault)
        self.assertEqual(codes(report), ["root-missing"])
        self.assertEqual(report["counts"].get("errors", 0), 0)

    def test_a_transcript_outside_the_root_is_an_error(self):
        board_note(self.vault, "medha")
        note(self.vault / "private" / "sessions" / "x.md", "---\nkind: transcript\n---\n# x\n")
        report = layout.audit(self.vault)
        self.assertIn("transcript-outside-sessions", codes(report))
        self.assertEqual(report["counts"]["errors"], 1)

    def test_a_curated_note_outside_the_journal_is_a_warning(self):
        board_note(self.vault, "medha")
        note(self.vault / "private" / "claude-code" / "sessions" / "s.md",
             "---\nkind: session\n---\n# s\n")
        report = layout.audit(self.vault)
        self.assertIn("journal-outside-root", codes(report))
        self.assertEqual(report["counts"]["errors"], 0)

    def test_a_reserved_slug_is_an_error(self):
        board_note(self.vault, "sessions")
        report = layout.audit(self.vault)
        self.assertIn("reserved-name", codes(report))
        self.assertEqual(report["counts"]["errors"], 1)

    def test_two_registries_are_reported(self):
        board_note(self.vault, "medha")
        note(self.vault / "elsewhere" / "other" / "project.md",
             "---\ntitle: other\nproject: other\nstatus: active\n---\n# other\n")
        report = layout.audit(self.vault)
        self.assertIn("boards-outside-root", codes(report))
        self.assertEqual(report["counts"]["boards_outside"], 1)

    def test_legacy_project_records_are_named_not_moved(self):
        board_note(self.vault, "medha")
        note(self.vault / "private" / "projects" / "batons" / "project.md",
             "---\ntitle: Baton\nproject_id: baton\nstatus: active\n---\n# Baton\n")
        report = layout.audit(self.vault)
        self.assertIn("legacy-project-records", codes(report))
        self.assertNotIn("boards-outside-root", codes(report))
        self.assertTrue((self.vault / "private" / "projects" / "batons" / "project.md").exists())

    def test_harness_without_index(self):
        board_note(self.vault, "medha")
        note(self.vault / "medha" / "sessions" / "codex" / "a.md", "---\nkind: transcript\n---\n")
        report = layout.audit(self.vault)
        self.assertIn("harness-without-index", codes(report))

    def test_folder_without_board(self):
        board_note(self.vault, "medha")
        note(self.vault / "medha" / "orphan" / "idea.md", "# idea\n")
        report = layout.audit(self.vault)
        self.assertIn("folder-without-board", codes(report))

    def test_render_names_the_fix(self):
        report = layout.audit(self.vault)
        text = layout.render(report)
        self.assertIn("root-missing", text)
        self.assertIn("→", text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
