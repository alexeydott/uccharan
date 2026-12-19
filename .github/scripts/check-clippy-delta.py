#!/usr/bin/env python3
"""Keep legacy warnings visible without letting the fork add new ones."""

import argparse
from collections import Counter
import json
import os
import re
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryFile


SCOPES = {
    "workspace": ("--workspace", "--all-targets"),
    "models": ("-p", "uccharan", "--features", "models", "--all-targets"),
}


def display_path(path, workspace):
    p = Path(path)
    if p.is_absolute():
        p = Path(os.path.relpath(p, workspace)) if p.is_relative_to(workspace) else p
    return p.as_posix()


def diagnostics(workspace, scope, target_dir=None):
    command = ["cargo", "clippy", "--locked", *scope, "--message-format=json", "--", "--cap-lints", "warn"]
    env = os.environ.copy()
    if target_dir is not None:
        env["CARGO_TARGET_DIR"] = str(target_dir)
    found = Counter()
    with TemporaryFile(mode="w+", encoding="utf-8") as output:
        # Stderr is not discarded. Non-lint compiler or build errors remain fatal.
        result = subprocess.run(command, cwd=workspace, env=env, stdout=output)
        output.seek(0)
        for line in output:
            entry = json.loads(line)
            if entry.get("reason") != "compiler-message":
                continue
            message = entry["message"]
            if message["level"] == "error":
                raise RuntimeError(message["rendered"] or message["message"])
            if message["level"] != "warning" or re.fullmatch(r"\d+ warnings? emitted", message["message"]):
                continue
            code = (message["code"] or {}).get("code", "uncoded warning")
            target = display_path(entry["target"]["src_path"], workspace)
            spans = tuple(sorted(
                (display_path(s["file_name"], workspace), s["line_start"], s["column_start"], s["line_end"], s["column_end"])
                for s in message["spans"] if s["is_primary"]
            ))
            found[(target, code, message["message"], spans)] += 1
        result.check_returncode()
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path, help="exact pre-profile fork main checkout")
    parser.add_argument("--scope", choices=SCOPES, help="run only this section for local diagnosis")
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    baseline = args.baseline.resolve(strict=True)
    if baseline == root or not (baseline / "Cargo.toml").is_file():
        parser.error("expected a separate baseline workspace")
    expected = os.environ.get("CLIPPY_BASE")
    if expected:
        actual = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=baseline, text=True).strip()
        if actual != expected:
            parser.error("baseline checkout does not match CLIPPY_BASE")
    failed = False
    for name, flags in SCOPES.items():
        if args.scope and args.scope != name:
            continue
        print(f"Checking {name} lints against the original fork main", flush=True)
        # Cargo can reuse stale rmeta from a second checkout of the same library
        # and version. Do not share build artifacts across the source revisions.
        old = diagnostics(baseline, flags, baseline / "target")
        current = diagnostics(root, flags)
        new = current - old
        for diagnostic, count in sorted(current.items()):
            target, code, message, spans = diagnostic
            location = ", ".join(f"{p}:{line}:{col}" for p, line, col, _, _ in spans) or target
            status = f"NEW {new[diagnostic]}/{count}" if diagnostic in new else f"existing {count}"
            print(f"{status}: {location}: {code}: {message}")
        print(f"{name}: {sum(current.values())} total, {sum(new.values())} new")
        failed |= bool(new)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
