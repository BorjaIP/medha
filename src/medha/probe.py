"""Describe a store we do not understand yet, without reading it to conclusions.

Every harness that is not supported is a format nobody has mapped. The wrong move is to guess a
parser and produce notes that look right; the right one is to say what is there, in a shape a
person can read and hand back as a reader:

    medha probe ~/.cursor/projects

It opens nothing for writing, samples a few files instead of all of them, and reports keys and
counts — enough to write a parser and useless as a transcript, which is the point.
"""

from __future__ import annotations

import json
import sqlite3
from collections import Counter
from pathlib import Path

SAMPLE_FILES = 3
SAMPLE_LINES = 200


def _json_shape(value, depth: int = 0) -> str:
    if isinstance(value, dict):
        if depth >= 2:
            return "object"
        inner = ", ".join(f"{k}: {_json_shape(v, depth + 1)}" for k, v in list(value.items())[:12])
        return "{" + inner + "}"
    if isinstance(value, list):
        if not value:
            return "[]"
        return "[" + _json_shape(value[0], depth + 1) + f" ×{len(value)}]"
    if isinstance(value, str):
        return f"str({len(value)})"
    if value is None:
        return "null"
    return type(value).__name__


def _probe_jsonl(path: Path) -> dict:
    types: Counter = Counter()
    keys: Counter = Counter()
    root = ""
    lines = 0
    try:
        with path.open("r", encoding="utf-8", errors="replace") as handle:
            for line in handle:
                line = line.strip()
                if not line:
                    continue
                lines += 1
                if lines > SAMPLE_LINES:
                    break
                try:
                    item = json.loads(line)
                except json.JSONDecodeError:
                    types["<not json>"] += 1
                    continue
                if isinstance(item, dict):
                    keys.update(item.keys())
                    kind = item.get("type") or item.get("role") or item.get("kind") or "?"
                    types[str(kind)] += 1
                    if not root:
                        root = _json_shape(item)
                else:
                    types[type(item).__name__] += 1
    except OSError as exc:
        return {"error": str(exc)}
    return {"format": "jsonl", "lines_sampled": min(lines, SAMPLE_LINES),
            "record_types": dict(types.most_common(8)),
            "keys": dict(keys.most_common(15)), "first_record": root}


def _probe_json(path: Path) -> dict:
    try:
        data = json.loads(path.read_text(encoding="utf-8", errors="replace")[:400_000])
    except (OSError, json.JSONDecodeError) as exc:
        return {"error": str(exc)}
    out: dict[str, object] = {"format": "json", "root": _json_shape(data)}
    if isinstance(data, list) and data:
        out["is_array_of_records"] = isinstance(data[0], dict)
        out["records"] = len(data)
        if isinstance(data[0], dict):
            out["keys"] = sorted(data[0].keys())[:15]
    elif isinstance(data, dict):
        out["keys"] = sorted(data.keys())[:15]
        for key in ("messages", "turns", "history", "conversation", "items"):
            if isinstance(data.get(key), list):
                out["records"] = len(data[key])
                break
    return out


def _probe_sqlite(path: Path) -> dict:
    try:
        conn = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    except sqlite3.Error as exc:
        return {"error": str(exc)}
    try:
        tables = [r[0] for r in conn.execute(
            "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name")]
        out: dict[str, object] = {"format": "sqlite", "tables": {}}
        for table in tables[:12]:
            try:
                columns = [r[1] for r in conn.execute(f"PRAGMA table_info({table})")]
                count = conn.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
            except sqlite3.Error:
                continue
            out["tables"][table] = {"columns": columns, "rows": count}
        return out
    finally:
        conn.close()


def _probe_file(path: Path) -> dict:
    suffix = path.suffix.lower()
    if suffix == ".jsonl":
        return _probe_jsonl(path)
    if suffix == ".json":
        return _probe_json(path)
    if suffix in (".db", ".sqlite", ".sqlite3"):
        return _probe_sqlite(path)
    if suffix in (".md", ".txt", ".log"):
        try:
            return {"format": "text", "bytes": path.stat().st_size,
                    "first_line": path.read_text(encoding="utf-8", errors="replace")
                    .splitlines()[0][:120]}
        except (OSError, IndexError):
            return {"format": "text"}
    return {"format": suffix or "unknown", "bytes": path.stat().st_size}


def probe(target: Path) -> dict:
    """A description of a file or a folder: what it is, how much, and what a record looks like."""
    target = Path(target).expanduser()
    if not target.exists():
        return {"path": str(target), "error": "not found"}
    if target.is_file():
        return {"path": str(target), "files": 1, "sample": {target.name: _probe_file(target)}}

    files = [p for p in target.rglob("*") if p.is_file()]
    by_suffix: Counter = Counter(p.suffix.lower() or "<none>" for p in files)
    candidates = sorted((p for p in files if p.suffix.lower() in
                         (".jsonl", ".json", ".db", ".sqlite", ".sqlite3", ".md")),
                        key=lambda p: -p.stat().st_size)
    sample = {}
    for path in candidates[:SAMPLE_FILES]:
        rel = str(path.relative_to(target))
        sample[rel] = _probe_file(path)
    biggest = max(files, key=lambda p: p.stat().st_size) if files else None
    return {
        "path": str(target),
        "files": len(files),
        "bytes": sum(p.stat().st_size for p in files),
        "by_extension": dict(by_suffix.most_common(8)),
        "biggest": str(biggest.relative_to(target)) if biggest else "",
        "sample": sample,
    }


def render(report: dict) -> str:
    if "error" in report:
        return f"{report['path']}: {report['error']}"
    lines = [f"{report['path']}"]
    if report.get("files", 0) > 1 or "by_extension" in report:
        size = report.get("bytes", 0) / 1e6
        lines.append(f"{report['files']} files · {size:.1f}M")
        for suffix, count in (report.get("by_extension") or {}).items():
            lines.append(f"  {count:6} {suffix}")
        lines.append(f"  biggest: {report.get('biggest', '')}")
    for name, shape in (report.get("sample") or {}).items():
        lines.append(f"\n{name}")
        if "error" in shape:
            lines.append(f"  error: {shape['error']}")
            continue
        for key, value in shape.items():
            if isinstance(value, dict):
                if not value:
                    continue
                lines.append(f"  {key}:")
                for inner_key, inner_value in list(value.items())[:12]:
                    lines.append(f"    {inner_key}: {inner_value}")
            elif isinstance(value, list):
                lines.append(f"  {key}: {', '.join(str(v) for v in value[:12])}")
            else:
                lines.append(f"  {key}: {value}")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    import argparse

    parser = argparse.ArgumentParser(prog="medha probe",
                                     description="Describe an unknown store so a reader can be written.")
    parser.add_argument("path")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)
    report = probe(Path(args.path))
    if args.json:
        print(json.dumps(report, indent=2, ensure_ascii=False, default=str))
    else:
        print(render(report))
    return 1 if "error" in report else 0


if __name__ == "__main__":
    raise SystemExit(main())
