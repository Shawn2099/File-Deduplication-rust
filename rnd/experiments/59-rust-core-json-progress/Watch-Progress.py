#!/usr/bin/env python3
"""Render flushed Czkawka JSONL progress as a terminal spinner/bar."""

from __future__ import annotations

import json
import shutil
import sys
import time
from pathlib import Path


def render(event: dict[str, object], frame: int) -> bool:
    width = max(60, shutil.get_terminal_size((120, 24)).columns - 1)
    kind = event.get("event")
    if kind == "progress":
        stage = str(event.get("stage", ""))
        label = str(event.get("label", ""))
        if event.get("is_indeterminate"):
            message = f"{('|', '/', '-', '\\')[frame % 4]} {stage} | {label}"
        else:
            percent = event.get("overall_percent")
            stage_percent = event.get("stage_percent")
            if not isinstance(percent, (int, float)):
                percent = stage_percent if isinstance(stage_percent, (int, float)) else 0
            percent = max(0, min(100, int(percent)))
            bar_width = min(40, width - 12)
            filled = percent * bar_width // 100
            bar = "#" * filled + "-" * (bar_width - filled)
            message = f"[{bar}] {percent:3d}% {stage} | {label}"
        sys.stdout.write("\r" + message[:width].ljust(width))
        sys.stdout.flush()
        return False

    if kind == "complete":
        sys.stdout.write(
            f"\nScan ended: {event.get('status')} | groups: {event.get('duplicate_groups')}"
            f"\nResult JSON: {event.get('result_file')}\n"
        )
        sys.stdout.flush()
        return True
    return False


def main() -> int:
    if len(sys.argv) != 2:
        print(f"Usage: {Path(sys.argv[0]).name} <progress.jsonl>", file=sys.stderr)
        return 2

    progress_path = Path(sys.argv[1])
    with progress_path.open("r", encoding="utf-8") as stream:
        latest = None
        for line in stream:
            if line.strip():
                latest = json.loads(line)
        if latest is not None and render(latest, 0):
            return 0

        frame = 0
        while True:
            line = stream.readline()
            if not line:
                time.sleep(0.1)
                frame += 1
                continue
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            if render(event, frame):
                return 0
            frame += 1


if __name__ == "__main__":
    raise SystemExit(main())
