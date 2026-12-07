"""`medha probe`: describe a store nobody has mapped, without guessing at a parser.

    python3 tests/probe-test.py
"""

from __future__ import annotations

import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from medha import probe  # noqa: E402


class Probe(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        self.store = self.root / "store"
        self.store.mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def _jsonl(self, name: str, records: list) -> Path:
        path = self.store / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
        return path

    def test_jsonl_reports_types_and_keys(self):
        self._jsonl("a.jsonl", [
            {"type": "user", "timestamp": "2026-01-01", "message": {"role": "user", "content": "hi"}},
            {"type": "assistant", "timestamp": "2026-01-01", "message": {"role": "assistant", "content": "yo"}},
            {"type": "tool", "payload": {"name": "bash"}},
        ])
        report = probe.probe(self.store)
        sample = report["sample"]["a.jsonl"]
        self.assertEqual(sample["format"], "jsonl")
        self.assertEqual(sample["record_types"]["user"], 1)
        self.assertIn("type", sample["keys"])
        self.assertIn("first_record", sample)

    def test_json_array_of_records(self):
        (self.store / "chat.json").write_text(json.dumps(
            [{"role": "user", "content": "a"}, {"role": "assistant", "content": "b"}]),
            encoding="utf-8")
        sample = probe.probe(self.store)["sample"]["chat.json"]
        self.assertTrue(sample["is_array_of_records"])
        self.assertEqual(sample["records"], 2)

    def test_json_object_with_messages(self):
        (self.store / "s.json").write_text(json.dumps(
            {"id": "x", "messages": [{"role": "user", "text": "a"}]}), encoding="utf-8")
        sample = probe.probe(self.store)["sample"]["s.json"]
        self.assertEqual(sample["records"], 1)

    def test_sqlite_lists_tables_and_rows(self):
        db = self.store / "state.db"
        conn = sqlite3.connect(db)
        conn.execute("CREATE TABLE sessions (id TEXT, title TEXT)")
        conn.execute("INSERT INTO sessions VALUES ('a', 'b')")
        conn.execute("CREATE TABLE messages (session_id TEXT, role TEXT, content TEXT)")
        conn.commit()
        conn.close()
        sample = probe.probe(self.store)["sample"]["state.db"]
        self.assertEqual(sample["format"], "sqlite")
        self.assertEqual(sample["tables"]["sessions"]["rows"], 1)
        self.assertIn("content", sample["tables"]["messages"]["columns"])

    def test_a_broken_line_is_counted_not_fatal(self):
        path = self.store / "broken.jsonl"
        path.write_text('{"type": "user"}\nnot json at all\n', encoding="utf-8")
        sample = probe.probe(self.store)["sample"]["broken.jsonl"]
        self.assertEqual(sample["record_types"]["<not json>"], 1)

    def test_folder_summary_counts_and_biggest(self):
        self._jsonl("a.jsonl", [{"type": "user"}])
        (self.store / "big.jsonl").write_text('{"type":"user"}\n' * 500, encoding="utf-8")
        report = probe.probe(self.store)
        self.assertEqual(report["files"], 2)
        self.assertEqual(report["biggest"], "big.jsonl")
        self.assertGreater(report["bytes"], 1000)

    def test_missing_path_is_an_error_not_a_traceback(self):
        report = probe.probe(self.root / "nope")
        self.assertIn("error", report)
        self.assertEqual(probe.main([str(self.root / "nope")]), 1)

    def test_sampling_stops_early_on_huge_files(self):
        rows = [{"type": "user", "n": i} for i in range(1000)]
        self._jsonl("huge.jsonl", rows)
        sample = probe.probe(self.store)["sample"]["huge.jsonl"]
        self.assertLessEqual(sample["lines_sampled"], probe.SAMPLE_LINES)

    def test_render_says_something_useful(self):
        self._jsonl("a.jsonl", [{"type": "user", "message": {"role": "user"}}])
        text = probe.render(probe.probe(self.store))
        self.assertIn("jsonl", text)
        self.assertIn("record_types", text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
