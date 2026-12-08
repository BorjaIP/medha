"""`medha mcp` speaks JSON-RPC and `medha digest` says what to open with.

    python3 tests/mcp-test.py

The server is a subprocess on purpose: the thing the harnesses start is a process on a pipe, so
the test starts a process on a pipe. A test that imported `handle()` would pass while the
launcher, the shebang or the line protocol was broken.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SERVER = ROOT / "src" / "medha" / "mcp.py"


def board_note(root: Path, slug: str) -> None:
    folder = root / "medha" / slug
    folder.mkdir(parents=True, exist_ok=True)
    body = (
        f"---\ntitle: {slug}\nproject: {slug}\nstatus: active\n---\n# {slug}\n\n## Tasks\n"
        f"- [ ] #task owner::agent status::backlog priority::high type::feature slug::{slug}-one\n"
        f"  **Title:** {slug} one\n"
        f"  **Acceptance:** 1. `bash tests/run.sh` passes.\n"
        f"- [ ] #task owner::agent status::review priority::low type::fix slug::{slug}-two\n"
        f"  **Title:** {slug} two\n"
        f"  **Trace:** abc1234\n"
    )
    (folder / "project.md").write_text(body, encoding="utf-8")


def config(home: Path, vault: Path) -> None:
    folder = home / ".config" / "medha"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "config.md").write_text(f"vault: {vault}\n", encoding="utf-8")


class Serve:
    """One server process, a conversation, nothing shared between tests."""

    def __init__(self, home: Path):
        self.proc = subprocess.Popen(
            [sys.executable, str(SERVER)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, env={**os.environ, "HOME": str(home), "XDG_CONFIG_HOME": str(home / ".config")},
        )
        self.next_id = 0

    def ask(self, method: str, params: dict | None = None, notify: bool = False) -> dict | None:
        self.next_id += 1
        request = {"jsonrpc": "2.0", "method": method}
        if not notify:
            request["id"] = self.next_id
        if params:
            request["params"] = params
        self.proc.stdin.write(json.dumps(request) + "\n")
        self.proc.stdin.flush()
        if notify:
            return None
        line = self.proc.stdout.readline()
        if not line:
            raise AssertionError(f"server closed on {method}: {self.proc.stderr.read()}")
        return json.loads(line)

    def call(self, name: str, arguments: dict) -> dict:
        return self.ask("tools/call", {"name": name, "arguments": arguments})["result"]

    def close(self) -> None:
        self.proc.stdin.close()
        self.proc.wait(timeout=10)


class ServerTest(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.home = Path(self.tmp.name)
        self.vault = self.home / "vault"
        board_note(self.vault, "atlas")
        config(self.home, self.vault)
        self.server = Serve(self.home)

    def tearDown(self) -> None:
        self.server.close()
        self.tmp.cleanup()

    def test_initialize_answers_with_tools_capability(self) -> None:
        reply = self.server.ask("initialize", {"protocolVersion": "2025-06-18",
                                               "capabilities": {}, "clientInfo": {"name": "t"}})
        self.assertEqual(reply["result"]["protocolVersion"], "2025-06-18")
        self.assertIn("tools", reply["result"]["capabilities"])
        self.assertEqual(reply["result"]["serverInfo"]["name"], "medha")

    def test_initialize_answers_with_its_own_version(self) -> None:
        # Echoing the client's version would promise a protocol this server never implemented.
        reply = self.server.ask("initialize", {"protocolVersion": "1999-01-01"})
        self.assertEqual(reply["result"]["protocolVersion"], "2025-06-18")

    def test_notifications_get_no_response(self) -> None:
        self.server.ask("notifications/initialized", notify=True)
        reply = self.server.ask("ping")
        self.assertEqual(reply["result"], {})

    def test_tools_list_carries_the_seven_and_a_schema(self) -> None:
        tools = self.server.ask("tools/list")["result"]["tools"]
        self.assertEqual(
            [t["name"] for t in tools],
            ["medha_status", "medha_list", "medha_ready", "medha_review",
             "medha_add", "medha_start", "medha_done"],
        )
        for tool in tools:
            self.assertEqual(tool["inputSchema"]["type"], "object")
            self.assertTrue(tool["description"])

    def test_list_reads_the_board(self) -> None:
        result = self.server.call("medha_list", {})
        self.assertFalse(result["isError"])
        self.assertIn("atlas-one", result["content"][0]["text"])
        self.assertIn("atlas-two", result["content"][0]["text"])

    def test_review_names_the_queue(self) -> None:
        self.assertIn("atlas-two", self.server.call("medha_review", {})["content"][0]["text"])

    def test_status_counts_by_state(self) -> None:
        text = self.server.call("medha_status", {})["content"][0]["text"]
        self.assertIn('"in-progress": 0', text)
        self.assertIn('"review": 1', text)

    def test_done_without_a_trace_is_refused_by_the_server(self) -> None:
        result = self.server.call("medha_done", {"project": "atlas", "slug": "atlas-one"})
        self.assertTrue(result["isError"])
        self.assertIn("trace", result["content"][0]["text"].lower())

    def test_add_and_start_write_through_board(self) -> None:
        added = self.server.call("medha_add", {"project": "atlas", "title": "from mcp",
                                               "priority": "low", "type": "chore"})
        self.assertFalse(added["isError"], added)
        started = self.server.call("medha_start", {"project": "atlas", "slug": "from-mcp",
                                                   "run": "test"})
        self.assertFalse(started["isError"], started)
        self.assertIn("from-mcp", self.server.call("medha_list", {"status": "in-progress"})
                      ["content"][0]["text"])

    def test_a_vault_outside_the_config_is_refused(self) -> None:
        # The MCP schema says "a vault listed in ~/.config/medha/config.md" and board.vault_root
        # enforces it. A reviewer reading only mcp.py cannot see that, so the check is pinned
        # here: if the server ever stops refusing, this test says so before a note is written.
        outside = self.home / "elsewhere"
        board_note(outside, "other")
        note = outside / "medha" / "other" / "project.md"
        before = note.read_text()
        result = self.server.call("medha_list", {"vault": str(outside)})
        self.assertTrue(result["isError"])
        self.assertIn("not allowed", result["content"][0]["text"])
        self.assertEqual(note.read_text(), before)

    def test_unknown_tool_is_an_error_not_a_crash(self) -> None:
        reply = self.server.ask("tools/call", {"name": "medha_nope", "arguments": {}})
        self.assertIn("error", reply)
        self.assertEqual(reply["error"]["code"], -32602)

    def test_garbage_line_does_not_kill_the_server(self) -> None:
        self.server.proc.stdin.write("this is not json\n")
        self.server.proc.stdin.flush()
        reply = json.loads(self.server.proc.stdout.readline())
        self.assertEqual(reply["error"]["code"], -32700)
        self.assertEqual(self.server.ask("ping")["result"], {})

    def test_valid_json_that_is_not_a_request_does_not_kill_it(self) -> None:
        for line in ("null", "[1,2]", '"x"'):
            with self.subTest(line=line):
                self.server.proc.stdin.write(line + "\n")
                self.server.proc.stdin.flush()
                reply = json.loads(self.server.proc.stdout.readline())
                self.assertEqual(reply["error"]["code"], -32600)
        self.assertEqual(self.server.ask("ping")["result"], {})


class DigestTest(unittest.TestCase):
    def run_digest(self, home: Path, hook: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, "-m", "medha.cli", "digest", "--hook", hook],
            cwd=str(ROOT), text=True, capture_output=True,
            env={**os.environ, "PYTHONPATH": str(ROOT / "src"), "HOME": str(home),
                 "XDG_CONFIG_HOME": str(home / ".config")},
        )

    def test_claude_gets_plain_text(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            vault = home / "vault"
            board_note(vault, "atlas")
            config(home, vault)
            out = self.run_digest(home, "claude")
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertTrue(out.stdout.startswith("medha: 2 tasks"), out.stdout)
            self.assertIn("waiting on you: atlas-two", out.stdout)

    def test_codex_gets_json(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            vault = home / "vault"
            board_note(vault, "atlas")
            config(home, vault)
            out = self.run_digest(home, "codex")
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertIn("additionalContext", json.loads(out.stdout))

    def test_no_vault_still_exits_zero(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out = self.run_digest(Path(tmp), "claude")
            self.assertEqual(out.returncode, 0, out.stderr)
            self.assertIn("no vault", out.stdout.lower())


if __name__ == "__main__":
    unittest.main(verbosity=2)
