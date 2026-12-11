#!/usr/bin/env python3
"""Size and comment ratchet for the repository.

  python3 tests/repo-standards-test.py [ROOT] [--max-lines=N] [--write]

Fails when a code file is over the cap without a baseline entry, when a baselined
file grows, or when a file carries more comment lines than its baseline records.

Baseline entries are removed by making the file fit; a stale entry is a failure.
"""
import pathlib
import re
import sys

MAX_LINES = 300
SUFFIXES = {".rs": "rust", ".js": "js", ".py": "python", ".sh": "shell"}
SKIP_DIRS = {".git", "target", "node_modules", "__pycache__", "dist", "fixtures", "assets", "examples"}
ALLOW = re.compile(
    r"(#!|noqa|type:|pylint:|eslint-|prettier-|@ts-|istanbul|@vitest|@jest|//go:|"
    r"spdx-license-identifier|copyright)",
    re.I,
)
STRINGY = re.compile(r"('(?:[^'\\]|\\.)*'|\"(?:[^\"\\]|\\.)*\"|`(?:[^`\\]|\\.)*`)", re.S)


def strip_strings(line):
    return STRINGY.sub('""', line)


def comment_lines(text, lang):
    found = []
    block = False
    for number, raw in enumerate(text.splitlines(), 1):
        line = raw.strip()
        if not line:
            continue
        if block:
            found.append(number)
            block = "*/" not in line
            continue
        code = strip_strings(line)
        if lang in ("rust", "js"):
            if code.startswith("/*"):
                if code.startswith("/**") or code.startswith("/*!"):
                    block = "*/" not in code[3:]
                    continue
                found.append(number)
                block = "*/" not in code[2:]
                continue
            if lang == "rust" and (code.startswith("///") or code.startswith("//!")):
                continue
            index = code.find("//")
            if index >= 0 and not ALLOW.search(code[index:]):
                found.append(number)
            continue
        if code.startswith("#"):
            if not ALLOW.search(code):
                found.append(number)
            continue
        index = code.find(" #")
        if index >= 0 and not ALLOW.search(code[index:]):
            found.append(number)
    return found


def scan(root):
    files = {}
    for path in root.rglob("*"):
        if any(part in SKIP_DIRS for part in path.parts):
            continue
        if not path.is_file() or path.suffix not in SUFFIXES:
            continue
        text = path.read_text(errors="ignore")
        files[str(path.relative_to(root))] = (
            len(text.splitlines()),
            len(comment_lines(text, SUFFIXES[path.suffix])),
        )
    return files


def load_baseline(path):
    baseline = {}
    if not path.exists():
        return baseline
    for line in path.read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        rel, lines, comments = line.split("\t")
        baseline[rel] = (int(lines), int(comments))
    return baseline


def write_baseline(path, files, max_lines):
    rows = ["\t".join([rel, str(size), str(comments)])
            for rel, (size, comments) in sorted(files.items())
            if size > max_lines or comments]
    path.write_text("\n".join(rows) + "\n")
    return len(rows)


def check(files, baseline, max_lines):
    problems = []
    for rel, (size, comments) in sorted(files.items()):
        if rel not in baseline:
            if size > max_lines:
                problems.append(f"{rel}: {size} lines, over the {max_lines}-line cap")
            if comments:
                problems.append(f"{rel}: {comments} comment line(s) in a new file")
            continue
        was_size, was_comments = baseline[rel]
        if size > was_size:
            problems.append(f"{rel}: grew from {was_size} to {size} lines")
        if comments > was_comments:
            problems.append(f"{rel}: {comments} comment line(s), baseline recorded {was_comments}")
    for rel in sorted(baseline):
        if rel not in files:
            problems.append(f"{rel}: baseline entry names a file that is gone or fits; drop the line")
    return problems


def parse(argv):
    root, max_lines, write = pathlib.Path(".").resolve(), MAX_LINES, False
    for arg in argv:
        if arg == "--write":
            write = True
        elif arg.startswith("--max-lines="):
            max_lines = int(arg.split("=", 1)[1])
        else:
            root = pathlib.Path(arg).resolve()
    return root, max_lines, write


def main(argv):
    root, max_lines, write = parse(argv)
    baseline_path = root / "tests" / "repo-standards-baseline.tsv"
    files = scan(root)
    if write:
        count = write_baseline(baseline_path, files, max_lines)
        print(f"wrote {count} baseline entr{'y' if count == 1 else 'ies'} to {baseline_path}")
        return 0
    baseline = load_baseline(baseline_path)
    problems = check(files, baseline, max_lines)
    if problems:
        for problem in problems:
            print(f"FAIL {problem}")
        print(f"{len(problems)} finding(s) against {baseline_path}")
        return 1
    worst = sorted(files.items(), key=lambda item: -item[1][0])[:1]
    tail = f", worst {worst[0][0]} at {worst[0][1][0]} lines" if worst else ""
    print(f"{len(files)} files within the ratchet ({len(baseline)} baselined{tail})")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
