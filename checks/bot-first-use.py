#!/usr/bin/env python3
"""Summarize recent, completed synthetic Telegram first-use sessions."""

import argparse
import json
from pathlib import Path
import time


TASKS = ("first-mix", "try-edit", "find-more")
MAX_AGE = 5 * 24 * 60 * 60


def latest(directory):
    results = []
    for path in directory.glob("*/chat.json"):
        state = json.loads(path.read_text())
        if "verdict" not in state:
            continue
        verdict = state["verdict"]
        when = state["finished_at"]
        if (verdict not in ("PASS", "STUCK") or type(when) is not int
                or not state.get("finding") or not state.get("transcript")
                or (verdict == "PASS" and int(state["renders"]) < 1)):
            raise ValueError(f"unreadable finished receipt in {directory.name}")
        results.append((when, verdict))
    return max(results, default=(0, "UNKNOWN"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--home", required=True, type=Path)
    home = parser.parse_args().home
    now = time.time()
    readings = {}
    for task in TASKS:
        try:
            when, verdict = latest(home / "bot-first-use" / task)
        except (OSError, KeyError, TypeError, ValueError):
            when, verdict = 0, "UNKNOWN"
        readings[task] = verdict if 0 <= now - when <= MAX_AGE else "UNKNOWN"
    code = 2 if "STUCK" in readings.values() else (3 if "UNKNOWN" in readings.values() else 0)
    print("Bot first use: " + ", ".join(f"{task}={value}" for task, value in readings.items()))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
