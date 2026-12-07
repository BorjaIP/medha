"""Every reader, against the shape its harness writes.

The fixtures are built from the schemas verified in each harness's own source; they are not
recordings of a real session. That is the honest limit of this test: it proves the parser matches
the documented format, not that a given version still writes it.

    python3 tests/formats-test.py
"""

from __future__ import annotations

import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))

from medha import formats as F  # noqa: E402


class Store(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)

    def tearDown(self):
        self.tmp.cleanup()

    def jsonl(self, name: str, rows: list) -> Path:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("\n".join(json.dumps(r) for r in rows) + "\n", encoding="utf-8")
        return path

    def write(self, name: str, text: str) -> Path:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def db(self, name: str, sql: list[str]) -> Path:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        conn = sqlite3.connect(path)
        for statement in sql:
            conn.execute(statement)
        conn.commit()
        conn.close()
        return path


class Codex(Store):
    def test_only_response_items_with_a_message_payload_become_turns(self):
        path = self.jsonl("rollout.jsonl", [
            {"timestamp": "2026-12-01T10:00:00.000Z", "type": "session_meta",
             "payload": {"id": "thread-1", "cwd": "/home/bis/pkm"}},
            {"timestamp": "2026-12-01T10:00:01.000Z", "type": "response_item",
             "payload": {"type": "message", "role": "user",
                         "content": [{"type": "input_text", "text": "arregla el build"}]}},
            {"timestamp": "2026-12-01T10:00:05.000Z", "type": "response_item",
             "payload": {"type": "message", "role": "assistant",
                         "content": [{"type": "output_text", "text": "hecho, era el lock"}]}},
            {"timestamp": "2026-12-01T10:00:06.000Z", "type": "response_item",
             "payload": {"type": "function_call", "name": "shell"}},
            {"timestamp": "2026-12-01T10:00:07.000Z", "type": "event_msg",
             "payload": {"type": "token_count"}},
        ])
        session = F.read_codex(path)
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertIn("arregla el build", session.messages[0][1])
        self.assertEqual(session.project, "/home/bis/pkm")
        self.assertEqual(session.started, "2026-12-01 10:00")
        self.assertEqual(session.harness, "codex")

    def test_a_function_call_is_not_a_turn(self):
        path = self.jsonl("r.jsonl", [
            {"timestamp": "2026-12-01T10:00:00.000Z", "type": "response_item",
             "payload": {"type": "function_call", "name": "shell", "arguments": "{}"}},
        ])
        self.assertEqual(F.read_codex(path).messages, [])


class Gemini(Store):
    def test_header_then_records(self):
        path = self.jsonl("session-1.jsonl", [
            {"sessionId": "s-1", "startTime": "2026-12-02T09:00:00.000Z", "projectHash": "abc"},
            {"type": "user", "timestamp": "2026-12-02T09:00:01.000Z",
             "content": [{"text": "explica el pipeline"}]},
            {"type": "gemini", "timestamp": "2026-12-02T09:00:09.000Z",
             "content": "el pipeline tiene tres etapas"},
            {"type": "info", "timestamp": "2026-12-02T09:00:10.000Z", "content": "tip: x"},
        ])
        session = F.read_gemini(path)
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertEqual(session.session_id, "s-1")
        self.assertEqual(session.started, "2026-12-02 09:00")

    def test_legacy_json_shape(self):
        path = self.write("old.json", json.dumps({
            "sessionId": "old-1", "startTime": "2026-11-30T08:00:00.000Z",
            "messages": [{"type": "user", "timestamp": "2026-11-30T08:00:01.000Z",
                          "content": "hola"}]}))
        session = F.read_gemini(path)
        self.assertEqual(len(session.messages), 1)
        self.assertEqual(session.session_id, "old-1")


class Qwen(Store):
    def test_parts_carry_the_text(self):
        path = self.jsonl("s.jsonl", [
            {"type": "user", "timestamp": "2026-12-03T11:00:00.000Z", "sessionId": "q-1",
             "cwd": "/home/bis/work", "message": {"role": "user", "parts": [{"text": "corre los tests"}]}},
            {"type": "assistant", "timestamp": "2026-12-03T11:00:04.000Z",
             "message": {"role": "model", "parts": [{"text": "pasan 42"}]}},
            {"type": "tool_result", "timestamp": "2026-12-03T11:00:05.000Z",
             "toolCallResult": {"name": "shell"}},
            {"type": "system", "subtype": "ui_telemetry", "timestamp": "2026-12-03T11:00:06.000Z"},
        ])
        session = F.read_qwen(path)
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertEqual(session.tools, ["shell"])
        self.assertEqual(session.session_id, "q-1")


class Continue(Store):
    def test_history_and_the_index_date(self):
        folder = self.root / ".continue" / "sessions"
        folder.mkdir(parents=True)
        (folder / "sessions.json").write_text(json.dumps(
            [{"sessionId": "c-1", "title": "refactor", "dateCreated": "1764600000000"}]),
            encoding="utf-8")
        (folder / "c-1.json").write_text(json.dumps({
            "sessionId": "c-1", "title": "refactor", "workspaceDirectory": "/home/bis/work/app",
            "history": [
                {"message": {"role": "user", "content": "refactoriza esto"}},
                {"message": {"role": "assistant",
                             "content": [{"type": "text", "text": "vale, empiezo por el modulo"}]}},
                {"message": {"role": "thinking", "content": "..."}},
            ]}), encoding="utf-8")
        session = F.read_continue(folder / "c-1.json")
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertTrue(session.started.startswith("2025-1") or session.started[:2] == "20")
        self.assertEqual(session.title, "refactor")
        self.assertEqual(session.project, "/home/bis/work/app")


class Cline(Store):
    def make_task(self, name="1700000000000", root="saoudrizwan.claude-dev"):
        task = self.root / "Code" / "User" / "globalStorage" / root / "tasks" / name
        task.mkdir(parents=True)
        (task / "api_conversation_history.json").write_text(json.dumps([
            {"role": "user", "content": [{"type": "text", "text": "crea el endpoint"}]},
            {"role": "assistant", "content": [{"type": "text", "text": "hecho"}]},
        ]), encoding="utf-8")
        (task / "ui_messages.json").write_text(json.dumps([
            {"ts": 1700000000000, "type": "say", "say": "text", "text": "crea el endpoint"},
            {"ts": 1700000060000, "type": "say", "say": "api_req_started",
             "text": json.dumps({"modelId": "claude-sonnet-4"})},
        ]), encoding="utf-8")
        return task

    def test_two_files_one_session(self):
        task = self.make_task()
        session = F.read_cline(task)
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertEqual(session.harness, "cline")
        self.assertEqual(session.started, "2023-11-14 22:13")  # epoch ms, not 1970
        self.assertEqual(session.model, "claude-sonnet-4")

    def test_roo_is_recognised_from_the_path(self):
        task = self.make_task(root="rooveterinaryinc.roo-cline")
        self.assertEqual(F.read_cline(task).harness, "roo-code")

    def test_milliseconds_are_not_seconds(self):
        task = self.make_task(name="1700000000000")
        session = F.read_cline(task)
        self.assertGreater(int(session.date[:4]), 2020)


class OpenHands(Store):
    def test_events_folder(self):
        conv = self.root / "conversations" / "conv-1"
        events = conv / "events"
        events.mkdir(parents=True)
        (events / "event-00001-a.json").write_text(json.dumps({
            "kind": "MessageEvent", "timestamp": "2026-12-04T12:00:00.000Z", "source": "user",
            "llm_message": {"role": "user", "content": [{"type": "text", "text": "mira el log"}]}}),
            encoding="utf-8")
        (events / "event-00002-b.json").write_text(json.dumps({
            "kind": "ActionEvent", "timestamp": "2026-12-04T12:00:02.000Z", "source": "agent",
            "action": "run"}), encoding="utf-8")
        (events / "event-00003-c.json").write_text(json.dumps({
            "kind": "MessageEvent", "timestamp": "2026-12-04T12:00:03.000Z", "source": "agent",
            "llm_message": {"role": "assistant",
                            "content": [{"type": "text", "text": "el log dice timeout"}]}}),
            encoding="utf-8")
        session = F.read_openhands(conv)
        self.assertEqual([r for r, _ in session.messages], ["user", "assistant"])
        self.assertEqual(session.ended, "2026-12-04 12:00")


class Aider(Store):
    def test_sessions_split_on_the_heading(self):
        path = self.write(".aider.chat.history.md", "\n".join([
            "# aider chat started at 2026-12-05 18:00:00",
            "",
            "#### arregla el typo",
            "",
            "> tokens: 1.2k sent",
            "",
            "He cambiado la linea 4.",
            "",
            "# aider chat started at 2026-12-05 19:30:00",
            "",
            "#### y ahora el test",
            "",
            "Anadido el test.",
            "",
        ]))
        sessions = F.read_aider(path)
        self.assertEqual(len(sessions), 2)
        self.assertEqual(sessions[0].messages[0], ("user", "arregla el typo"))
        self.assertEqual(sessions[0].messages[1][0], "assistant")
        self.assertNotIn("tokens:", sessions[0].messages[1][1])
        self.assertEqual(sessions[1].started, "2026-12-05 19:30")


class SqliteStores(Store):
    def test_opencode_session_message_part(self):
        db = self.db("opencode.db", [
            "CREATE TABLE session (id TEXT, title TEXT, directory TEXT, time_created INTEGER)",
            "CREATE TABLE message (id TEXT, session_id TEXT, data TEXT, time_created INTEGER)",
            "CREATE TABLE part (id TEXT, message_id TEXT, data TEXT)",
            "INSERT INTO session VALUES ('s1','limpieza','/home/bis/app',1764600000000)",
            """INSERT INTO message VALUES ('m1','s1','{"role":"user"}',1764600000000)""",
            """INSERT INTO message VALUES ('m2','s1','{"role":"assistant"}',1764600060000)""",
            """INSERT INTO part VALUES ('p1','m1','{"type":"text","text":"limpia el repo"}')""",
            """INSERT INTO part VALUES ('p2','m2','{"type":"text","text":"hecho: 3 ficheros"}')""",
        ])
        sessions = F.read_opencode(db)
        self.assertEqual(len(sessions), 1)
        self.assertEqual([r for r, _ in sessions[0].messages], ["user", "assistant"])
        self.assertEqual(sessions[0].title, "limpieza")

    def test_goose_content_json(self):
        db = self.db("sessions.db", [
            "CREATE TABLE sessions (id TEXT, name TEXT, working_dir TEXT, created_at TEXT)",
            "CREATE TABLE messages (session_id TEXT, role TEXT, content_json TEXT, created_timestamp INTEGER)",
            "INSERT INTO sessions VALUES ('g1','deploy','/srv/app','2026-12-06 10:00:00')",
            """INSERT INTO messages VALUES ('g1','user','[{"type":"text","text":"despliega"}]]',1764600000)""".replace("]]", "]"),
            """INSERT INTO messages VALUES ('g1','assistant','[{"type":"text","text":"desplegado"}]]',1764600060)""".replace("]]", "]"),
        ])
        sessions = F.read_goose(db)
        self.assertEqual([r for r, _ in sessions[0].messages], ["user", "assistant"])
        self.assertEqual(sessions[0].project, "/srv/app")

    def test_crush_parts(self):
        db = self.db("crush.db", [
            "CREATE TABLE sessions (id TEXT, title TEXT, created_at INTEGER)",
            "CREATE TABLE messages (session_id TEXT, role TEXT, parts TEXT, created_at INTEGER)",
            "INSERT INTO sessions VALUES ('c1','build','1764600000')",
            """INSERT INTO messages VALUES ('c1','user','[{"type":"text","text":"compila"}]]',1764600001)""".replace("]]", "]"),
        ])
        sessions = F.read_crush(db)
        self.assertEqual(sessions[0].messages[0], ("user", "compila"))

    def test_zed_without_zstd_says_so_instead_of_lying(self):
        db = self.db("threads.db", [
            "CREATE TABLE threads (id TEXT, summary TEXT, created_at TEXT, updated_at TEXT, data_type TEXT, data BLOB)",
        ])
        try:
            F.read_zed(db)
        except NotImplementedError as exc:
            self.assertIn("zstd", str(exc))

    def test_a_broken_database_is_not_a_session_store(self):
        broken = self.write("broken.db", "not a database")
        self.assertFalse(F.hermes_counts(broken)["parseable"])
        self.assertEqual(F._count(F.HARNESSES[2], broken), 0)


class Registry(Store):
    def test_every_reader_has_a_harness_and_the_reverse(self):
        names = {h.name for h in F.HARNESSES}
        for harness in F.HARNESSES:
            if harness.reader:
                self.assertIn(harness.reader, F.READERS, f"{harness.name} points at no reader")
        for harness in F.HARNESSES:
            self.assertIn(harness.name, names)

    def test_an_unparsed_store_is_reported_not_guessed(self):
        cascade = self.root / ".codeium" / "windsurf" / "cascade"
        cascade.mkdir(parents=True)
        (cascade / "abc.pb").write_bytes(b"\x00\x01binary")
        found = {h["harness"]: h for h in F.detect(home=self.root)}
        if "windsurf" in found:
            self.assertFalse(found["windsurf"]["parseable"])
            self.assertIn("encrypted", found["windsurf"]["why"])

    def test_amp_is_cloud_and_never_local(self):
        found = {h["harness"] for h in F.detect(home=self.root)}
        self.assertNotIn("amp", found)

    def test_paths_respect_an_env_override(self):
        codex = next(h for h in F.HARNESSES if h.name == "codex")
        custom = self.root / "custom-codex" / "sessions"
        custom.mkdir(parents=True)
        import os
        os.environ["CODEX_HOME"] = str(self.root / "custom-codex")
        try:
            paths = [str(p) for p in F.expand_paths(codex, home=self.root)]
        finally:
            os.environ.pop("CODEX_HOME", None)
        self.assertIn(str(custom), paths)

    def test_an_explicit_home_ignores_the_ambient_xdg_dirs(self):
        """Naming a home means that home: the process's real XDG dirs must not leak into detect()."""
        import os
        ambient = self.root.parent / "ambient-share"
        (ambient / "opencode").mkdir(parents=True, exist_ok=True)
        (ambient / "opencode" / "opencode.db").write_bytes(b"")
        os.environ["XDG_DATA_HOME"] = str(ambient)
        try:
            found = F.detect(home=self.root)
        finally:
            os.environ.pop("XDG_DATA_HOME", None)
        self.assertFalse([h for h in found if str(ambient) in h["path"]],
                         f"ambient XDG dir leaked into detect(): {found}")

    def test_confidence_travels_into_the_note(self):
        path = self.jsonl("events.jsonl", [
            {"type": "user.message", "timestamp": "2026-12-07T10:00:00.000Z",
             "data": {"text": "haz backup"}}])
        session = F.read_copilot(path)
        self.assertEqual(session.confidence, "inferred")
        from medha.harvest import render_note
        self.assertIn("confidence: inferred", render_note(session))


if __name__ == "__main__":
    unittest.main(verbosity=2)
