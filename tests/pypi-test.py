#!/usr/bin/env python3
"""The pip package must be the same ledger, not a second one.

Three things are checked: the packaged module is byte-identical to the one the
Hermes plugin loads (a drift here is how the two surfaces start disagreeing),
the version matches the manifest, and a whole task round-trip works through the
installed entry point in a throwaway vault.
"""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src" / "medha"
failures = []


def check(name: str, ok: bool, detail: str = "") -> None:
    if ok:
        print(f"ok   {name}")
    else:
        failures.append(name)
        print(f"FAIL {name}{': ' + detail if detail else ''}")


packaged = (SRC / "board.py").read_bytes()
plugin = (ROOT / "hermes" / "board.py").read_bytes()
check("the pip package ships the same board as the plugin", packaged == plugin,
      "src/medha/board.py and hermes/board.py differ; copy one over the other")

init = (SRC / "__init__.py").read_text()
version = init.split('__version__ = "', 1)[-1].split('"', 1)[0]
manifest = json.loads((ROOT / "manifest.json").read_text())
check("the package version matches manifest.json", version == manifest["version"],
      f"{version} != {manifest['version']}")
pyproject = (ROOT / "pyproject.toml").read_text()
check("the package version matches pyproject.toml", f'version = "{version}"' in pyproject,
      "pyproject.toml still names another version")

with tempfile.TemporaryDirectory() as vault, tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, PYTHONPATH=str(ROOT / "src"), XDG_CONFIG_HOME=home)

    def run(*args, expect=0):
        out = subprocess.run([sys.executable, "-m", "medha.cli", *args],
                             capture_output=True, text=True, env=env, cwd=vault)
        if out.returncode != expect:
            raise AssertionError(f"{' '.join(args)} -> {out.returncode}: {out.stderr.strip()}")
        return out.stdout

    run("init", "Atlas", "--vault", vault)
    run("add", "Wire the receipt", "--project", "atlas", "--priority", "high",
        "--type", "feature", "--vault", vault)
    run("start", "wire-the-receipt", "--project", "atlas", "--vault", vault)
    run("done", "wire-the-receipt", "--project", "atlas", "--trace", "commit abc1234",
        "--vault", vault)
    listing = json.loads(run("list", "--vault", vault, "--json"))
    check("the CLI closes a task with a receipt",
          len(listing) == 1 and listing[0]["status"] == "done", str(listing))
    note = (Path(vault) / "medha" / "atlas" / "project.md").read_text()
    check("the note carries the trace the CLI was given", "commit abc1234" in note)
    run("list", "--vault", vault, "--status", "done")
    status = run("status", "--vault", vault)
    check("status exits 0 on a coherent vault", "atlas" in status, status)

if failures:
    print(f"{len(failures)} package test(s) failed")
    raise SystemExit(1)
print("pypi-test.py passes")
