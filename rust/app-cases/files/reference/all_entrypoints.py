#!/usr/bin/env python3
"""Reference dispatcher for recording every original CLI entry point.

This file is only a test/reference harness. It is never imported or invoked by
the Rust runtime.
"""

import subprocess
import sys

MODULES = {
    "mini": "minisweagent.run.mini",
    "mini-swe-agent": "minisweagent.run.mini",
    "mini-extra": "minisweagent.run.utilities.mini_extra",
    "mini-e": "minisweagent.run.utilities.mini_extra",
    "hello-world": "minisweagent.run.hello_world",
    "inspector": "minisweagent.run.utilities.inspector",
    "inspect": "minisweagent.run.utilities.inspector",
    "i": "minisweagent.run.utilities.inspector",
    "config": "minisweagent.run.utilities.config",
    "swebench": "minisweagent.run.benchmarks.swebench",
    "swebench-single": "minisweagent.run.benchmarks.swebench_single",
    "programbench": "minisweagent.run.benchmarks.programbench",
}


def main(argv: list[str]) -> int:
    if not argv or argv[0] in ("-h", "--help"):
        print("usage: all_entrypoints.py <entrypoint> [args...]")
        print("entrypoints: " + ", ".join(sorted(MODULES)))
        return 0
    entrypoint, *args = argv
    module = MODULES.get(entrypoint)
    if module is None:
        print(f"unknown entrypoint: {entrypoint}", file=sys.stderr)
        return 2
    return subprocess.run([sys.executable, "-m", module, *args]).returncode


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
