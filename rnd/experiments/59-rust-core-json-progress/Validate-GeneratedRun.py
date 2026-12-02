#!/usr/bin/env python3
"""Validate the Rust wrapper against generated-only files and independent SHA-256 membership."""

from __future__ import annotations

import hashlib
import json
import random
import subprocess
import sys
import time
from pathlib import Path


def inventory(root: Path, output: Path) -> dict[str, tuple[int, str, int]]:
    files: dict[str, tuple[int, str, int]] = {}
    for path in root.rglob("*"):
        if not path.is_file() or output == path or output in path.parents:
            continue
        stat = path.stat()
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        files[str(path.resolve())] = (stat.st_size, digest, stat.st_mtime_ns)
    return files


def expected_groups(files: dict[str, tuple[int, str, int]]) -> set[frozenset[str]]:
    buckets: dict[tuple[int, str], set[str]] = {}
    for path, (size, digest, _) in files.items():
        buckets.setdefault((size, digest), set()).add(path)
    return {frozenset(paths) for paths in buckets.values() if len(paths) > 1}


def create_fixture(root: Path) -> None:
    same_a = bytes(range(256)) * 128
    same_b = b"small-duplicate-content"
    same_c = b"abc"
    files = {
        "group-one/a.bin": same_a,
        "group-one/b-copy.bin": same_a,
        "group-one/c-copy.bin": same_a,
        "group-two/a.dat": same_b,
        "group-two/b.dat": same_b,
        "small/a.txt": same_c,
        "small/b.txt": same_c,
        "empty/a.empty": b"",
        "empty/b.empty": b"",
        "negative/same-size-a.bin": b"AAAA-different-content",
        "negative/same-size-b.bin": b"BBBB-different-content",
    }
    for relative_path, content in files.items():
        path = root / relative_path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(content)

    unique_dir = root / "unique-files"
    unique_dir.mkdir()
    rng = random.Random(59)
    for index in range(6000):
        (unique_dir / f"unique-{index:05}.bin").write_bytes(rng.randbytes(1024 + index % 17))


def fail(message: str) -> None:
    raise RuntimeError(message)


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {Path(sys.argv[0]).name} <release-executable>", file=sys.stderr)
        return 2

    executable = Path(sys.argv[1]).resolve()
    if not executable.is_file():
        fail(f"Wrapper executable not found: {executable}")

    generated_root = Path(__file__).resolve().parent / "generated-data"
    generated_root.mkdir(exist_ok=True)
    root = generated_root / f"run-{int(time.time())}"
    root.mkdir()
    output = root / "_wrapper-output"
    output.mkdir()
    create_fixture(root)

    before = inventory(root, output)
    expected = expected_groups(before)
    result_path = output / "results.json"
    progress_path = output / "progress.jsonl"
    completed = subprocess.run(
        [
            str(executable),
            "--root",
            str(root),
            "--output-dir",
            str(output),
            "--threads",
            "2",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if completed.returncode != 0:
        fail(f"Wrapper returned {completed.returncode}; stderr={completed.stderr[-2000:]}")
    if completed.stdout:
        fail("Wrapper wrote non-JSON result text to stdout")
    if completed.stderr:
        fail("Wrapper wrote unexpected non-progress text to stderr")
    if not result_path.is_file() or not progress_path.is_file():
        fail("Expected JSON result and JSONL progress files were not written")

    result = json.loads(result_path.read_text(encoding="utf-8"))
    after = inventory(root, output)
    if before != after:
        fail("Generated input files changed during the scan")

    actual = {
        frozenset(str(Path(member["path"]).resolve()) for member in group["members"])
        for group in result["groups"]
    }
    if actual != expected:
        fail(f"Duplicate group membership differs from independent SHA-256 ground truth: {actual ^ expected}")
    if result["status"] != "completed":
        fail(f"Generated-data scan was not complete: {result['status']}")
    if result["deletion_enabled"] or result["cache_enabled"]:
        fail("Read-only/cache-off run invariants were not recorded")
    if result["summary"]["groups"] != 4 or result["summary"]["members"] != 9:
        fail(f"Unexpected generated duplicate counts: {result['summary']}")
    if any("_wrapper-output" in member["path"] for group in result["groups"] for member in group["members"]):
        fail("Wrapper output directory appeared in the scan results")

    events = [json.loads(line) for line in progress_path.read_text(encoding="utf-8").splitlines()]
    progress = [event for event in events if event.get("event") == "progress"]
    complete = [event for event in events if event.get("event") == "complete"]
    if not progress or len(complete) != 1:
        fail(f"Expected live progress plus one completion event; saw {len(progress)} progress events")
    if [event["sequence"] for event in progress] != sorted(event["sequence"] for event in progress):
        fail("Progress sequence numbers are not monotonic")
    if any(event.get("is_indeterminate") and event.get("stage_percent") is not None for event in progress):
        fail("An indeterminate progress event included a percentage")
    if complete[0]["status"] != result["status"]:
        fail("Progress completion status disagrees with result JSON")

    print(json.dumps({
        "status": "passed",
        "generated_input_files": len(before),
        "sha256_ground_truth_groups": len(expected),
        "wrapper_groups": len(actual),
        "progress_events": len(progress),
        "result_file": str(result_path),
        "progress_file": str(progress_path),
    }, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except Exception as error:
        print(json.dumps({"status": "failed", "error": str(error)}), file=sys.stderr)
        raise SystemExit(1)
