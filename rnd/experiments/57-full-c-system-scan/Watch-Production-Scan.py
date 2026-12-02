#!/usr/bin/env python3
"""Read-only live watcher for Experiment 57's monitored Windows C: scan.

The watcher reads run.json, status.json and launch.json. It never signals or
stops the Czkawka process. It appends its own JSON Lines log to the run folder.
"""

from __future__ import annotations

import argparse
import csv
import ctypes
import json
import os
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


FINAL_STATES = {
    "completed",
    "failed_or_incomplete",
    "stopped_low_disk_space",
    "worker_error",
}


def parse_args() -> argparse.Namespace:
    default_run_root = Path(__file__).resolve().parent / "win11"
    parser = argparse.ArgumentParser(
        description=(
            "Watch the full-C scan's monitor files. This reports recorded metrics; "
            "Czkawka does not expose bytes-scanned or percentage progress."
        )
    )
    parser.add_argument(
        "--run-dir",
        type=Path,
        help="Run directory (defaults to the newest production-run-* directory).",
    )
    parser.add_argument(
        "--interval",
        type=float,
        default=5.0,
        help="Seconds between reads; monitor data itself updates every 15 seconds (default: 5).",
    )
    parser.add_argument(
        "--stale-seconds",
        type=float,
        default=90.0,
        help="Mark the monitor sample stale after this many seconds (default: 90).",
    )
    parser.add_argument(
        "--log-file",
        type=Path,
        help="JSON Lines output path (default: <run-dir>/python-watch.jsonl).",
    )
    parser.add_argument(
        "--jsonl",
        action="store_true",
        help="Print each new sample as one JSON line instead of a human-readable summary.",
    )
    parser.add_argument(
        "--once",
        action="store_true",
        help="Print one current snapshot and exit.",
    )
    parser.add_argument(
        "--background",
        action="store_true",
        help="Start a detached watcher that survives this shell/session, then exit.",
    )
    parser.add_argument(
        "--background-child",
        action="store_true",
        help=argparse.SUPPRESS,
    )
    return parser.parse_args()


def newest_run(run_root: Path) -> Path:
    candidates = sorted(
        (p for p in run_root.glob("production-run-*") if p.is_dir()),
        key=lambda p: p.name,
    )
    if not candidates:
        raise FileNotFoundError(f"No production-run-* directory found under {run_root}")
    return candidates[-1]


def read_json(path: Path, attempts: int = 4) -> dict[str, Any]:
    last_error: Exception | None = None
    for attempt in range(attempts):
        try:
            with path.open("r", encoding="utf-8-sig") as handle:
                value = json.load(handle)
            if not isinstance(value, dict):
                raise ValueError(f"Expected a JSON object in {path}")
            return value
        except (OSError, json.JSONDecodeError, ValueError) as exc:
            last_error = exc
            if attempt + 1 < attempts:
                time.sleep(0.15)
    assert last_error is not None
    raise last_error


def parse_timestamp(value: Any) -> datetime | None:
    if not isinstance(value, str) or not value:
        return None
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def safe_int(value: Any) -> int | None:
    try:
        return int(value) if value is not None else None
    except (TypeError, ValueError, OverflowError):
        return None


def gib(value: Any) -> float | None:
    number = safe_int(value)
    return round(number / (1024**3), 2) if number is not None else None


def mib(value: Any) -> float | None:
    number = safe_int(value)
    return round(number / (1024**2), 2) if number is not None else None


def cache_inventory(cache_path: Any) -> tuple[int | None, int | None]:
    if not isinstance(cache_path, str) or not cache_path:
        return None, None
    root = Path(cache_path)
    if not root.is_dir():
        return 0, 0
    count = 0
    total = 0
    try:
        for folder, dirs, files in os.walk(root, followlinks=False):
            dirs[:] = [name for name in dirs if not (Path(folder) / name).is_symlink()]
            for name in files:
                try:
                    item = Path(folder) / name
                    if item.is_symlink():
                        continue
                    stat = item.stat()
                    if item.is_file():
                        count += 1
                        total += stat.st_size
                except OSError:
                    continue
    except OSError:
        return None, None
    return count, total


def latest_metric_row(path: Path) -> dict[str, Any]:
    try:
        with path.open("r", encoding="utf-8-sig", newline="") as handle:
            rows = csv.DictReader(handle)
            selected: dict[str, Any] = {}
            for row in rows:
                if row.get("engine_cpu_seconds") not in (None, ""):
                    selected = row
            return selected
    except (OSError, csv.Error):
        return {}


def snapshot(run_dir: Path, cache_bytes_due: bool, stale_after: float) -> dict[str, Any]:
    run = read_json(run_dir / "run.json")
    sample = read_json(run_dir / "status.json")
    metric = latest_metric_row(run_dir / "metrics.csv")
    launch_path = run_dir / "launch.json"
    launch = read_json(launch_path) if launch_path.exists() else {}

    for key in (
        "elapsed_seconds",
        "engine_pid",
        "engine_cpu_seconds",
        "engine_working_set_bytes",
        "engine_private_bytes",
        "engine_threads",
        "approximate_system_cpu_percent",
        "available_ram_bytes",
        "total_ram_bytes",
        "c_free_bytes",
        "result_json_bytes",
    ):
        if sample.get(key) is None and metric.get(key) not in (None, ""):
            sample[key] = metric[key]

    now = datetime.now(timezone.utc)
    sample_time = parse_timestamp(sample.get("timestamp_utc")) or parse_timestamp(
        run.get("finished_utc")
    )
    started = parse_timestamp(run.get("started_utc"))
    final = parse_timestamp(run.get("finished_utc"))

    elapsed = safe_int(sample.get("elapsed_seconds"))
    if elapsed is None:
        elapsed_value = sample.get("elapsed_seconds")
        try:
            elapsed = int(float(elapsed_value)) if elapsed_value is not None else None
        except (TypeError, ValueError, OverflowError):
            elapsed = None
    if elapsed is None and final and started:
        elapsed = int((final - started).total_seconds())
    elif elapsed is None and started:
        elapsed = int((now - started).total_seconds())

    state = str(sample.get("status") or run.get("status") or "unknown")
    result_path = launch.get("result_path")
    if not isinstance(result_path, str):
        result_path = str(run_dir / "full-c-pretty.json")
    try:
        result_file_bytes = Path(result_path).stat().st_size
    except OSError:
        result_file_bytes = 0

    engine_cpu = sample.get("engine_cpu_seconds")
    try:
        average_cpu_cores = (
            round(float(engine_cpu) / elapsed, 2)
            if engine_cpu is not None and elapsed and elapsed > 0
            else None
        )
    except (TypeError, ValueError, ZeroDivisionError):
        average_cpu_cores = None

    stale_age = (now - sample_time).total_seconds() if sample_time else None
    cache_path = launch.get("cache_directory") or run.get("cache_directory")
    cache_files, cache_size = cache_inventory(cache_path) if cache_bytes_due else (None, None)

    return {
        "observed_utc": now.isoformat(timespec="seconds"),
        "run_directory": str(run_dir),
        "state": state,
        "sample_timestamp_utc": sample.get("timestamp_utc"),
        "sample_age_seconds": round(stale_age, 1) if stale_age is not None else None,
        "sample_stale": stale_age > stale_after if stale_age is not None else True,
        "elapsed_seconds": elapsed,
        "engine_pid": safe_int(sample.get("engine_pid") or run.get("engine_pid")),
        "engine_cpu_seconds": engine_cpu,
        "average_cpu_cores_since_start": average_cpu_cores,
        "process_working_set_mib": mib(sample.get("engine_working_set_bytes")),
        "process_private_memory_mib": mib(sample.get("engine_private_bytes")),
        "process_thread_count": safe_int(sample.get("engine_threads")),
        "approximate_system_cpu_percent": sample.get("approximate_system_cpu_percent"),
        "available_ram_gib": gib(sample.get("available_ram_bytes")),
        "c_free_gib": gib(sample.get("c_free_bytes")),
        "result_json_mib": mib(max(safe_int(sample.get("result_json_bytes")) or 0, result_file_bytes)),
        "result_path": result_path,
        "cache_directory": cache_path,
        "cache_file_count": cache_files,
        "cache_total_mib": mib(cache_size),
        "bytes_scanned": None,
        "progress_percent": None,
        "exit_code": safe_int(
            run.get("engine_exit_code")
            if run.get("engine_exit_code") is not None
            else sample.get("engine_exit_code")
        ),
        "error": run.get("error") or sample.get("error"),
    }


def format_duration(seconds: int | None) -> str:
    if seconds is None:
        return "unknown"
    hours, rem = divmod(max(0, seconds), 3600)
    minutes, seconds = divmod(rem, 60)
    days, hours = divmod(hours, 24)
    prefix = f"{days}d " if days else ""
    return f"{prefix}{hours:02d}:{minutes:02d}:{seconds:02d}"


def human_snapshot_lines(data: dict[str, Any]) -> list[str]:
    stale = " STALE" if data["sample_stale"] else ""
    lines = [
        f"[{data['observed_utc']}] {str(data['state']).upper()}{stale} | "
        f"elapsed {format_duration(data['elapsed_seconds'])} | "
        f"CPU {data['engine_cpu_seconds']}s "
        f"(avg {data['average_cpu_cores_since_start']} cores) | "
        f"RAM private {data['process_private_memory_mib']} MiB, "
        f"available {data['available_ram_gib']} GiB | "
        f"C: free {data['c_free_gib']} GiB | "
        f"JSON {data['result_json_mib']} MiB | "
        f"cache {data['cache_file_count']} files / {data['cache_total_mib']} MiB"
    ]
    if data.get("error"):
        lines.append(f"  error: {data['error']}")
    lines.append("  scanned bytes / percentage: not reported by the installed Czkawka CLI")
    return lines


def print_snapshot(data: dict[str, Any], jsonl: bool) -> None:
    if jsonl:
        print(json.dumps(data, ensure_ascii=False, separators=(",", ":")), flush=True)
    else:
        print("\n".join(human_snapshot_lines(data)), flush=True)


def append_live_log(path: Path, lines: list[str]) -> None:
    with path.open("a", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")


def pid_is_running(pid: int) -> bool:
    if pid <= 0:
        return False
    if os.name == "nt":
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
        kernel.OpenProcess.restype = ctypes.c_void_p
        kernel.CloseHandle.argtypes = [ctypes.c_void_p]
        handle = kernel.OpenProcess(0x1000, 0, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if handle:
            kernel.CloseHandle(handle)
            return True
        return ctypes.get_last_error() == 5  # ERROR_ACCESS_DENIED means the PID exists.
    try:
        os.kill(pid, 0)
    except PermissionError:
        return True
    except OSError:
        return False
    return True


def start_background(args: argparse.Namespace, run_dir: Path, log_path: Path) -> int:
    pid_path = run_dir / "python-watch.pid"
    console_path = run_dir / "python-watch-console.log"
    error_path = run_dir / "python-watch-errors.log"
    stop_path = run_dir / "python-watch.stop"

    if stop_path.exists():
        print(
            f"Stop marker already exists: {stop_path}. Remove it after checking that no watcher is running.",
            file=sys.stderr,
        )
        return 2
    if pid_path.exists():
        try:
            previous_pid = int(pid_path.read_text(encoding="ascii").strip())
        except (OSError, ValueError):
            previous_pid = -1
        if pid_is_running(previous_pid):
            print(f"Watcher already appears to be running as PID {previous_pid}.", file=sys.stderr)
            return 2
        try:
            pid_path.unlink()
        except OSError as exc:
            print(f"Cannot remove stale watcher PID file: {exc}", file=sys.stderr)
            return 2

    command = [
        sys.executable,
        "-u",
        str(Path(__file__).resolve()),
        "--run-dir",
        str(run_dir),
        "--interval",
        str(args.interval),
        "--stale-seconds",
        str(args.stale_seconds),
        "--log-file",
        str(log_path),
        "--background-child",
    ]
    if args.jsonl:
        command.append("--jsonl")

    try:
        with console_path.open("a", encoding="utf-8", newline="\n") as stdout, error_path.open(
            "a", encoding="utf-8", newline="\n"
        ) as stderr:
            if os.name == "nt":
                flags = getattr(subprocess, "DETACHED_PROCESS", 0x00000008)
                flags |= getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0x00000200)
                child = subprocess.Popen(
                    command,
                    stdin=subprocess.DEVNULL,
                    stdout=stdout,
                    stderr=stderr,
                    close_fds=True,
                    creationflags=flags,
                    env={**os.environ, "PYTHONUTF8": "1"},
                )
            else:
                child = subprocess.Popen(
                    command,
                    stdin=subprocess.DEVNULL,
                    stdout=stdout,
                    stderr=stderr,
                    close_fds=True,
                    start_new_session=True,
                    env={**os.environ, "PYTHONUTF8": "1"},
                )
        pid_path.write_text(f"{child.pid}\n", encoding="ascii")
    except OSError as exc:
        print(f"Could not start detached watcher: {exc}", file=sys.stderr)
        return 2

    print(f"Detached watcher started: PID {child.pid}")
    print(f"Run: {run_dir}")
    print(f"Live text output: {console_path}")
    print(f"Structured updates: {log_path}")
    print(f"Stop marker: create {stop_path} (this never stops Czkawka).")
    return 0


def main() -> int:
    args = parse_args()
    if args.interval <= 0 or args.stale_seconds <= 0:
        print("interval and stale-seconds must be positive", file=sys.stderr)
        return 2

    run_root = Path(__file__).resolve().parent / "win11"
    try:
        run_dir = args.run_dir.resolve() if args.run_dir else newest_run(run_root)
        if not run_dir.is_dir():
            raise FileNotFoundError(f"Run directory does not exist: {run_dir}")
        log_path = args.log_file.resolve() if args.log_file else run_dir / "python-watch.jsonl"
    except OSError as exc:
        print(f"watcher setup failed: {exc}", file=sys.stderr)
        return 2

    if args.background:
        if args.once:
            print("--background cannot be combined with --once", file=sys.stderr)
            return 2
        return start_background(args, run_dir, log_path)

    print(f"Watching {run_dir}", flush=True)
    print("Ctrl+C stops only this watcher; it does not stop the scan.", flush=True)
    print(f"Watcher log: {log_path}", flush=True)
    live_log_path = run_dir / "python-watch-live.log"

    last_token: tuple[Any, ...] | None = None
    last_heartbeat = 0.0
    last_cache_inventory = 0.0
    last_cache: tuple[int | None, int | None] = (None, None)
    stop_path = run_dir / "python-watch.stop"
    pid_path = run_dir / "python-watch.pid"
    try:
        with log_path.open("a", encoding="utf-8", newline="\n") as log:
            while True:
                if stop_path.exists():
                    print("Stop marker detected; stopping watcher only. Czkawka scan continues.", flush=True)
                    return 130
                try:
                    monotonic_now = time.monotonic()
                    inventory_due = monotonic_now - last_cache_inventory >= 60.0
                    data = snapshot(run_dir, inventory_due, args.stale_seconds)
                    if inventory_due:
                        last_cache = (
                            data["cache_file_count"],
                            safe_int(data["cache_total_mib"] * 1024 * 1024)
                            if data["cache_total_mib"] is not None
                            else None,
                        )
                        last_cache_inventory = monotonic_now
                    else:
                        data["cache_file_count"] = last_cache[0]
                        data["cache_total_mib"] = mib(last_cache[1])

                    token = (
                        data.get("sample_timestamp_utc"),
                        data.get("state"),
                        data.get("engine_cpu_seconds"),
                        data.get("result_json_mib"),
                    )
                    if token != last_token:
                        print_snapshot(data, args.jsonl)
                        live_lines = (
                            [json.dumps(data, ensure_ascii=False, separators=(",", ":"))]
                            if args.jsonl
                            else human_snapshot_lines(data)
                        )
                        append_live_log(live_log_path, live_lines)
                        log.write(json.dumps(data, ensure_ascii=False) + "\n")
                        log.flush()
                        last_token = token
                        last_heartbeat = monotonic_now
                    elif monotonic_now - last_heartbeat >= 60.0:
                        age = data.get("sample_age_seconds")
                        heartbeat = (
                            f"[{data['observed_utc']}] waiting for next monitor sample; "
                            f"last sample age {age}s, state {data['state']}"
                        )
                        print(heartbeat, flush=True)
                        append_live_log(live_log_path, [heartbeat])
                        last_heartbeat = monotonic_now

                    if data["state"] in FINAL_STATES:
                        return 0 if data["state"] == "completed" else 1
                    if args.once:
                        return 0
                except (OSError, json.JSONDecodeError, ValueError) as exc:
                    print(f"monitor read warning: {exc}; retrying", file=sys.stderr, flush=True)
                    if args.once:
                        return 2
                time.sleep(args.interval)
    except KeyboardInterrupt:
        print("Watcher stopped; scan continues independently.", flush=True)
        return 130
    except OSError as exc:
        print(f"watcher log error: {exc}", file=sys.stderr)
        return 2
    finally:
        if args.background_child and pid_path.exists():
            try:
                if int(pid_path.read_text(encoding="ascii").strip()) == os.getpid():
                    pid_path.unlink()
            except (OSError, ValueError):
                pass


if __name__ == "__main__":
    raise SystemExit(main())
