#!/usr/bin/env python3
"""Run a read-only Czkawka duplicate scan with console or JSONL progress.

`run --mode terminal` leaves the child's console streams attached so the
Czkawka 12.0.2 stage bar can render. `run --mode jsonl` requires an engine
build whose `dup --help` advertises a JSONL progress option; it parses
ProgressData-like JSON events and estimates ETA within the current stage.

Both modes write status.json, metrics.csv, run.json, stdout.txt, stderr.txt,
and progress.jsonl beneath the run directory. The `watch` subcommand displays
status from another PowerShell window without touching the scan process.
"""

from __future__ import annotations

import argparse
import csv
import ctypes
import datetime as dt
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any, TextIO


DEFAULT_ENGINE = Path(__file__).resolve().parents[2] / "engine" / "czkawka_cli.exe"
REQUIRED_OPTIONS = (
    "--directories",
    "--excluded-directories",
    "--minimal-file-size",
    "--search-method",
    "--hash-type",
    "--thread-number",
    "--pretty-file-to-save",
    "--do-not-print-results",
    "--ignore-error-code-on-found",
)
CREATE_NEW_PROCESS_GROUP = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0x00000200)
PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
PROCESS_QUERY_INFORMATION = 0x0400
PROCESS_VM_READ = 0x0010


def utc_now() -> str:
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def parser() -> argparse.ArgumentParser:
    root = argparse.ArgumentParser(description="Czkawka progress and telemetry runner")
    commands = root.add_subparsers(dest="command", required=True)

    run = commands.add_parser("run", help="launch a read-only duplicate scan")
    run.add_argument("--engine", type=Path, default=DEFAULT_ENGINE)
    run.add_argument("--root", type=Path, required=True, help="directory to scan")
    run.add_argument("--run-dir", type=Path, help="defaults to runs/run-<timestamp> beside this script")
    run.add_argument("--mode", choices=("terminal", "jsonl"), default="terminal")
    run.add_argument(
        "--progress-option",
        help="JSONL option for a compatible engine; required in jsonl mode and checked against dup --help",
    )
    run.add_argument("--interval", type=float, default=5.0, help="metrics sampling interval in seconds")
    run.add_argument("--minimum-free-gib", type=float, default=2.0, help="gracefully stop below this free-space reserve")
    run.add_argument("--threads", type=int, default=0)
    run.add_argument("--minimum-file-size", type=int, default=1)
    run.add_argument("--hash", choices=("BLAKE3", "CRC32", "XXH3"), default="BLAKE3")
    run.add_argument("--eta-warmup-seconds", type=float, default=5.0)
    run.add_argument("--eta-ewma-alpha", type=float, default=0.25)
    run.add_argument("--eta-stale-seconds", type=float, default=30.0,
                     help="hide ETA when stage counters have not advanced for this long")

    watch = commands.add_parser("watch", help="watch status.json from another console")
    watch.add_argument("--run-dir", type=Path, required=True)
    watch.add_argument("--interval", type=float, default=5.0)
    return root


def check_windows() -> None:
    if os.name != "nt":
        raise RuntimeError("This runner currently supports Windows only.")


def run_help(engine: Path) -> str:
    result = subprocess.run(
        [str(engine), "dup", "--help"],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=30,
    )
    if result.returncode != 0:
        raise RuntimeError(f"Could not read Czkawka duplicate help (exit {result.returncode}).")
    return result.stdout + result.stderr


def verify_options(help_text: str, options: tuple[str, ...]) -> None:
    missing = [
        option
        for option in options
        if not re.search(r"(?<![A-Za-z0-9-])" + re.escape(option) + r"(?![A-Za-z0-9-])", help_text)
    ]
    if missing:
        raise RuntimeError("Installed Czkawka help does not advertise required option(s): " + ", ".join(missing))


def verify_no_scan_running() -> None:
    # Avoid overlapping with the full-C production scan or another Czkawka run.
    if os.name != "nt":
        return
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

    class PROCESSENTRY32W(ctypes.Structure):
        _fields_ = [
            ("dwSize", ctypes.c_ulong),
            ("cntUsage", ctypes.c_ulong),
            ("th32ProcessID", ctypes.c_ulong),
            ("th32DefaultHeapID", ctypes.c_size_t),
            ("th32ModuleID", ctypes.c_ulong),
            ("cntThreads", ctypes.c_ulong),
            ("th32ParentProcessID", ctypes.c_ulong),
            ("pcPriClassBase", ctypes.c_long),
            ("dwFlags", ctypes.c_ulong),
            ("szExeFile", ctypes.c_wchar * 260),
        ]

    kernel32.CreateToolhelp32Snapshot.argtypes = [ctypes.c_ulong, ctypes.c_ulong]
    kernel32.CreateToolhelp32Snapshot.restype = ctypes.c_void_p
    kernel32.Process32FirstW.argtypes = [ctypes.c_void_p, ctypes.POINTER(PROCESSENTRY32W)]
    kernel32.Process32FirstW.restype = ctypes.c_int
    kernel32.Process32NextW.argtypes = [ctypes.c_void_p, ctypes.POINTER(PROCESSENTRY32W)]
    kernel32.Process32NextW.restype = ctypes.c_int
    kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
    kernel32.CloseHandle.restype = ctypes.c_int
    snapshot = kernel32.CreateToolhelp32Snapshot(0x00000002, 0)
    if snapshot == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())

    entry = PROCESSENTRY32W()
    entry.dwSize = ctypes.sizeof(entry)
    found: list[int] = []
    try:
        ok = kernel32.Process32FirstW(snapshot, ctypes.byref(entry))
        while ok:
            if entry.szExeFile.casefold() == "czkawka_cli.exe":
                found.append(int(entry.th32ProcessID))
            ok = kernel32.Process32NextW(snapshot, ctypes.byref(entry))
    finally:
        kernel32.CloseHandle(snapshot)
    if found:
        raise RuntimeError("Czkawka is already running (PID(s): " + ", ".join(map(str, found)) + "); refusing to overlap scans.")


def process_metrics(pid: int) -> dict[str, int | float | None]:
    result: dict[str, int | float | None] = {
        "engine_cpu_seconds": None,
        "engine_working_set_bytes": None,
        "engine_private_bytes": None,
    }
    if os.name != "nt":
        return result

    class FILETIME(ctypes.Structure):
        _fields_ = [("dwLowDateTime", ctypes.c_ulong), ("dwHighDateTime", ctypes.c_ulong)]

    class PROCESS_MEMORY_COUNTERS_EX(ctypes.Structure):
        _fields_ = [
            ("cb", ctypes.c_ulong),
            ("PageFaultCount", ctypes.c_ulong),
            ("PeakWorkingSetSize", ctypes.c_size_t),
            ("WorkingSetSize", ctypes.c_size_t),
            ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPagedPoolUsage", ctypes.c_size_t),
            ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
            ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
            ("PagefileUsage", ctypes.c_size_t),
            ("PeakPagefileUsage", ctypes.c_size_t),
            ("PrivateUsage", ctypes.c_size_t),
        ]

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel32.OpenProcess.argtypes = [ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
    kernel32.OpenProcess.restype = ctypes.c_void_p
    kernel32.GetProcessTimes.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(FILETIME),
        ctypes.POINTER(FILETIME),
        ctypes.POINTER(FILETIME),
        ctypes.POINTER(FILETIME),
    ]
    kernel32.GetProcessTimes.restype = ctypes.c_int
    kernel32.CloseHandle.argtypes = [ctypes.c_void_p]
    kernel32.CloseHandle.restype = ctypes.c_int
    psapi.GetProcessMemoryInfo.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(PROCESS_MEMORY_COUNTERS_EX),
        ctypes.c_ulong,
    ]
    psapi.GetProcessMemoryInfo.restype = ctypes.c_int
    handle = kernel32.OpenProcess(
        PROCESS_QUERY_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, False, pid
    )
    if not handle:
        return result
    try:
        created, exited, kernel, user = FILETIME(), FILETIME(), FILETIME(), FILETIME()
        if kernel32.GetProcessTimes(
            handle, ctypes.byref(created), ctypes.byref(exited), ctypes.byref(kernel), ctypes.byref(user)
        ):
            kernel_ticks = (kernel.dwHighDateTime << 32) | kernel.dwLowDateTime
            user_ticks = (user.dwHighDateTime << 32) | user.dwLowDateTime
            result["engine_cpu_seconds"] = round((kernel_ticks + user_ticks) / 10_000_000, 2)

        counters = PROCESS_MEMORY_COUNTERS_EX()
        counters.cb = ctypes.sizeof(counters)
        if psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            result["engine_working_set_bytes"] = int(counters.WorkingSetSize)
            result["engine_private_bytes"] = int(counters.PrivateUsage)
    finally:
        kernel32.CloseHandle(handle)
    return result


def available_ram_bytes() -> int | None:
    class MEMORYSTATUSEX(ctypes.Structure):
        _fields_ = [
            ("dwLength", ctypes.c_ulong),
            ("dwMemoryLoad", ctypes.c_ulong),
            ("ullTotalPhys", ctypes.c_ulonglong),
            ("ullAvailPhys", ctypes.c_ulonglong),
            ("ullTotalPageFile", ctypes.c_ulonglong),
            ("ullAvailPageFile", ctypes.c_ulonglong),
            ("ullTotalVirtual", ctypes.c_ulonglong),
            ("ullAvailVirtual", ctypes.c_ulonglong),
            ("ullAvailExtendedVirtual", ctypes.c_ulonglong),
        ]

    state = MEMORYSTATUSEX()
    state.dwLength = ctypes.sizeof(state)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.GlobalMemoryStatusEx.argtypes = [ctypes.POINTER(MEMORYSTATUSEX)]
    kernel32.GlobalMemoryStatusEx.restype = ctypes.c_int
    if not kernel32.GlobalMemoryStatusEx(ctypes.byref(state)):
        return None
    return int(state.ullAvailPhys)


def write_json_atomic(path: Path, value: dict[str, Any]) -> None:
    temporary = path.with_suffix(path.suffix + ".tmp")
    with temporary.open("w", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2)
        stream.write("\n")
    # Windows scanners and short-lived readers can transiently deny a rename.
    # Retry briefly so a telemetry write does not abort a long-running scan.
    for attempt in range(6):
        try:
            os.replace(temporary, path)
            return
        except PermissionError:
            if attempt == 5:
                raise
            time.sleep(0.1 * (2 ** attempt))


def append_csv(path: Path, data: dict[str, Any]) -> None:
    exists = path.exists()
    with path.open("a", encoding="utf-8", newline="") as stream:
        writer = csv.DictWriter(stream, fieldnames=list(data))
        if not exists:
            writer.writeheader()
        writer.writerow(data)
        stream.flush()


def optional_percent(event: dict[str, Any], *names: str) -> int | None:
    for name in names:
        value = event.get(name)
        if isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value) and value >= 0:
            return min(99, int(value))
    return None


def is_nonnegative_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value >= 0


def valid_progress_payload(event: dict[str, Any]) -> bool:
    required = {
        "type", "stage", "is_indeterminate", "entries_checked", "entries_to_check",
        "bytes_checked", "bytes_to_check", "stage_progress_percent", "overall_progress_percent",
    }
    if not required.issubset(event) or event.get("type") != "progress":
        return False
    if not isinstance(event.get("stage"), str) or not event["stage"].strip():
        return False
    if not isinstance(event.get("is_indeterminate"), bool):
        return False
    for name in ("entries_checked", "entries_to_check", "bytes_checked", "bytes_to_check"):
        if not is_nonnegative_int(event[name]):
            return False
    stage_percent = event["stage_progress_percent"]
    overall_percent = event["overall_progress_percent"]
    if stage_percent is None:
        if not event["is_indeterminate"]:
            return False
    elif not is_nonnegative_int(stage_percent) or stage_percent > 99:
        return False
    if overall_percent is not None and (
        not isinstance(overall_percent, int) or isinstance(overall_percent, bool)
        or overall_percent < -1 or overall_percent > 99
    ):
        return False
    if not event["is_indeterminate"]:
        if event["bytes_to_check"] > 0 and event["bytes_checked"] > event["bytes_to_check"]:
            return False
        if event["bytes_to_check"] == 0 and event["entries_to_check"] > 0 and event["entries_checked"] > event["entries_to_check"]:
            return False
    return True


def progress_stream_status(mode: str, counts: dict[str, int]) -> str:
    if mode != "jsonl":
        return "not_applicable"
    if counts["valid_progress_events"] == 0:
        return "unavailable"
    if counts["ignored_json_candidates"] > 0:
        return "partial"
    return "ok"


class ProgressEstimator:
    """Calculate a conservative ETA for the current determinate stage only."""

    def __init__(self, warmup_seconds: float, alpha: float, stale_seconds: float):
        self.warmup_seconds = warmup_seconds
        self.alpha = alpha
        self.stale_seconds = stale_seconds
        self.stage: str | None = None
        self.unit: str | None = None
        self.total: int | None = None
        self.previous_work: int | None = None
        self.previous_time: float | None = None
        self.stage_started: float | None = None
        self.last_advance: float | None = None
        self.eta_at_last_advance: int | None = None
        self.eta_reference_time: float | None = None
        self.rate: float | None = None
        self.latest: dict[str, Any] | None = None
        self.overall_percent: int | None = None
        self.stage_percent_floor: int | None = None

    def update(self, raw: dict[str, Any], now: float) -> dict[str, Any]:
        stage = raw["stage"]
        event_overall = optional_percent(raw, "overall_progress_percent")
        if event_overall is not None:
            self.overall_percent = event_overall if self.overall_percent is None else max(self.overall_percent, event_overall)
        if raw["is_indeterminate"]:
            self._reset(stage, None, None, now, None)
            self.stage_percent_floor = None
            return self._save({
                "progress_stage": stage,
                "progress_state": "indeterminate",
                "progress_unit": None,
                "progress_checked": None,
                "progress_total": None,
                "stage_progress_percent": None,
                "progress_rate_per_second": None,
                "stage_eta_seconds": None,
                "overall_progress_percent": None,
            })

        if raw["bytes_to_check"] > 0:
            work, total, unit = raw["bytes_checked"], raw["bytes_to_check"], "bytes"
        elif raw["entries_to_check"] > 0:
            work, total, unit = raw["entries_checked"], raw["entries_to_check"], "entries"
        else:
            self._reset(stage, None, None, now, None)
            self.stage_percent_floor = None
            return self._save({
                "progress_stage": stage,
                "progress_state": "indeterminate",
                "progress_unit": None,
                "progress_checked": None,
                "progress_total": None,
                "stage_progress_percent": None,
                "progress_rate_per_second": None,
                "stage_eta_seconds": None,
                "overall_progress_percent": None,
            })

        if work > total:
            self._reset(stage, unit, total, now, None)
            self.stage_percent_floor = None
            return self._save({
                "progress_stage": stage,
                "progress_state": "invalid_counters",
                "progress_unit": unit,
                "progress_checked": work,
                "progress_total": total,
                "stage_progress_percent": None,
                "progress_rate_per_second": None,
                "stage_eta_seconds": None,
                "overall_progress_percent": self.overall_percent,
            })

        same_stage_total = self.stage == stage and self.unit == unit and self.total == total
        counter_rollback = self.previous_work is not None and work < self.previous_work
        if not same_stage_total or counter_rollback:
            self._reset(stage, unit, total, now, work)
            if not same_stage_total:
                self.stage_percent_floor = None
            advanced = False
        elif self.previous_time is not None and self.previous_work is not None:
            elapsed = now - self.previous_time
            delta = work - self.previous_work
            advanced = delta > 0
            if elapsed > 0 and delta > 0:
                sample_rate = delta / elapsed
                self.rate = sample_rate if self.rate is None else self.alpha * sample_rate + (1 - self.alpha) * self.rate
                self.last_advance = now
        else:
            advanced = False
        self.previous_work = work
        self.previous_time = now

        stage_age = now - (self.stage_started if self.stage_started is not None else now)
        eta = None
        if self.rate and self.rate > 0 and stage_age >= self.warmup_seconds and work < total:
            eta = max(1, math.ceil((total - work) / self.rate))
        if advanced:
            self.eta_at_last_advance = eta
            self.eta_reference_time = now if eta is not None else None
        if work >= total:
            state = "awaiting_stage_transition"
        else:
            state = "determinate" if eta is not None else "warming_up"
        upstream_percent = raw["stage_progress_percent"]
        percent_adjusted = self.stage_percent_floor is not None and upstream_percent < self.stage_percent_floor
        stage_percent = max(self.stage_percent_floor, upstream_percent) if self.stage_percent_floor is not None else upstream_percent
        self.stage_percent_floor = stage_percent
        result = {
            "progress_stage": stage,
            "progress_state": state,
            "progress_unit": unit,
            "progress_checked": work,
            "progress_total": total,
            "stage_progress_percent": min(99, stage_percent),
            "progress_percent_adjusted_for_monotonicity": percent_adjusted,
            "progress_rate_per_second": round(self.rate, 2) if self.rate else None,
            "stage_eta_seconds": eta,
            "overall_progress_percent": self.overall_percent,
        }
        return self._save(result)

    def snapshot(self, now: float) -> dict[str, Any]:
        state = dict(self.latest or {})
        if (state.get("progress_state") in ("determinate", "warming_up")
                and self.last_advance is not None and now - self.last_advance >= self.stale_seconds):
            state["progress_state"] = "stale"
            state["progress_rate_per_second"] = None
            state["stage_eta_seconds"] = None
            self.rate = None
            self.eta_at_last_advance = None
            self.eta_reference_time = None
        elif (self.eta_at_last_advance is None and self.rate and self.rate > 0
                and self.stage_started is not None and self.previous_work is not None
                and self.total is not None and self.previous_work < self.total
                and now - self.stage_started >= self.warmup_seconds):
            self.eta_at_last_advance = max(1, math.ceil((self.total - self.previous_work) / self.rate))
            self.eta_reference_time = now
            state["progress_state"] = "determinate"
            state["progress_rate_per_second"] = round(self.rate, 2)
        if self.eta_at_last_advance is not None and self.eta_reference_time is not None:
            elapsed_since_advance = max(0.0, now - self.eta_reference_time)
            state["stage_eta_seconds"] = max(1, math.ceil(self.eta_at_last_advance - elapsed_since_advance))
        return state

    def _save(self, state: dict[str, Any]) -> dict[str, Any]:
        self.latest = state
        return dict(state)

    def _reset(self, stage: str, unit: str | None, total: int | None, now: float, work: int | None) -> None:
        self.stage = stage
        self.unit = unit
        self.total = total
        self.previous_work = work
        self.previous_time = now
        self.stage_started = now
        self.last_advance = now if work is not None else None
        self.eta_at_last_advance = None
        self.eta_reference_time = None
        self.rate = None


def parse_progress_line(line: str, estimator: ProgressEstimator) -> dict[str, Any] | None:
    candidate = line.strip()
    if candidate.startswith("data:"):
        candidate = candidate[5:].strip()
    try:
        raw = json.loads(candidate)
    except json.JSONDecodeError:
        return None
    if not isinstance(raw, dict) or not valid_progress_payload(raw):
        return None
    normalized = estimator.update(raw, time.monotonic())
    normalized["timestamp_utc"] = utc_now()
    normalized["raw_progress_event"] = raw
    return normalized


def stop_for_low_space(process: subprocess.Popen[str], run_dir: Path) -> None:
    # The child is placed in its own process group so Ctrl+Break targets only the scan.
    try:
        process.send_signal(signal.CTRL_BREAK_EVENT)
        process.wait(timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
    write_json_atomic(run_dir / "stop-reason.json", {
        "timestamp_utc": utc_now(),
        "reason": "root volume free space fell below configured reserve",
        "scan_process_exit_code": process.returncode,
    })


def stop_child(process: subprocess.Popen[str]) -> None:
    try:
        process.send_signal(signal.CTRL_BREAK_EVENT)
        process.wait(timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def run_scan(args: argparse.Namespace) -> int:
    check_windows()
    engine = args.engine.resolve()
    root = args.root.resolve()
    if not engine.is_file():
        raise FileNotFoundError(f"Czkawka executable not found: {engine}")
    if not root.is_dir():
        raise NotADirectoryError(f"Scan root is not a directory: {root}")
    if (args.interval <= 0 or args.minimum_free_gib <= 0 or args.eta_warmup_seconds < 0
            or args.eta_stale_seconds <= 0):
        raise ValueError("interval, minimum-free-gib and ETA stale-seconds must be positive; ETA warmup cannot be negative")
    if args.threads < 0 or args.minimum_file_size < 0:
        raise ValueError("threads and minimum-file-size cannot be negative")
    if not 0 < args.eta_ewma_alpha <= 1:
        raise ValueError("eta-ewma-alpha must be in the interval (0, 1]")
    if args.mode == "jsonl" and not args.progress_option:
        raise ValueError("jsonl mode requires --progress-option; the option will be checked against installed dup --help")
    if args.progress_option and not re.fullmatch(r"--[a-z0-9][a-z0-9-]*", args.progress_option):
        raise ValueError("progress-option must be a long option such as --json-progress")
    if args.mode == "terminal" and args.progress_option:
        raise ValueError("progress-option is only used with --mode jsonl")

    help_text = run_help(engine)
    verify_options(help_text, REQUIRED_OPTIONS)
    if args.mode == "jsonl":
        verify_options(help_text, (args.progress_option,))
    verify_no_scan_running()

    run_dir = (args.run_dir or (Path(__file__).resolve().parent / "runs" / f"run-{dt.datetime.now():%Y%m%d-%H%M%S}")).resolve()
    if run_dir == root or run_dir in root.parents:
        raise ValueError("run directory cannot equal or contain the scan root; choose a separate output directory")
    if run_dir.exists() and any(run_dir.iterdir()):
        raise FileExistsError(f"Run directory is not empty; refusing to overwrite: {run_dir}")
    run_dir.mkdir(parents=True, exist_ok=True)
    cache_dir = run_dir / "cache"
    cache_dir.mkdir(exist_ok=True)
    result_path = run_dir / "results-pretty.json"

    engine_args = [
        str(engine), "dup",
        "--directories", str(root),
        "--excluded-directories", str(run_dir),
        "--minimal-file-size", str(args.minimum_file_size),
        "--search-method", "HASH",
        "--hash-type", args.hash,
        "--thread-number", str(args.threads),
        "--pretty-file-to-save", str(result_path),
        "--do-not-print-results",
        "--ignore-error-code-on-found",
    ]
    if args.mode == "jsonl":
        engine_args.append(args.progress_option)
    environment = os.environ.copy()
    environment["CZKAWKA_CACHE_PATH"] = str(cache_dir)
    start = time.monotonic()
    command_record = {
        "started_utc": utc_now(),
        "status": "starting",
        "mode": args.mode,
        "engine": str(engine),
        "engine_version": subprocess.run([str(engine), "--version"], capture_output=True, text=True, check=False).stdout.strip(),
        "scan_root": str(root),
        "excluded_run_directory": str(run_dir),
        "command_argv": engine_args,
        "cache_directory": str(cache_dir),
        "result_path": str(result_path),
        "sample_seconds": args.interval,
        "minimum_free_bytes": int(args.minimum_free_gib * (1024**3)),
        "eta_warmup_seconds": args.eta_warmup_seconds,
        "eta_stale_seconds": args.eta_stale_seconds,
        "read_only": True,
        "progress_option": args.progress_option,
        "eta_policy": "stage ETA only; no whole-scan ETA; indeterminate stages have no ETA",
    }
    write_json_atomic(run_dir / "run.json", command_record)

    estimator = ProgressEstimator(args.eta_warmup_seconds, args.eta_ewma_alpha, args.eta_stale_seconds)
    progress_lock = threading.Lock()
    progress_event_counts = {"json_candidates": 0, "valid_progress_events": 0, "ignored_json_candidates": 0}
    progress_state: dict[str, Any] = {
        "progress_stage": None,
        "progress_state": "unavailable" if args.mode == "terminal" else "waiting_for_progress_event",
        "progress_unit": None,
        "progress_checked": None,
        "progress_total": None,
        "stage_progress_percent": None,
        "progress_rate_per_second": None,
        "stage_eta_seconds": None,
        "overall_progress_percent": None,
        "progress_stream_status": "waiting" if args.mode == "jsonl" else "not_applicable",
    }
    stdout_log = (run_dir / "stdout.txt").open("a", encoding="utf-8", errors="replace", newline="\n")
    stderr_log = (run_dir / "stderr.txt").open("a", encoding="utf-8", errors="replace", newline="\n")
    progress_log = (run_dir / "progress.jsonl").open("a", encoding="utf-8", newline="\n")
    try:
        try:
            if args.mode == "terminal":
                # Inherit the current PowerShell/console handles so indicatif sees a TTY.
                process = subprocess.Popen(engine_args, env=environment, creationflags=CREATE_NEW_PROCESS_GROUP)
            else:
                process = subprocess.Popen(
                    engine_args,
                    env=environment,
                    stdout=subprocess.PIPE,
                    stderr=subprocess.PIPE,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    bufsize=1,
                    creationflags=CREATE_NEW_PROCESS_GROUP,
                )
        except OSError as exc:
            command_record.update({"status": "worker_error", "finished_utc": utc_now(), "error": str(exc)})
            write_json_atomic(run_dir / "run.json", command_record)
            raise

        command_record.update({"status": "running", "engine_pid": process.pid})
        write_json_atomic(run_dir / "run.json", command_record)

        def drain_stdout() -> None:
            assert process.stdout is not None
            for text in process.stdout:
                stdout_log.write(text)
                stdout_log.flush()

        def drain_stderr() -> None:
            assert process.stderr is not None
            for text in process.stderr:
                if args.mode == "jsonl":
                    stripped = text.lstrip()
                    json_candidate = stripped.startswith("{") or stripped.startswith("data:")
                    if json_candidate:
                        with progress_lock:
                            progress_event_counts["json_candidates"] += 1
                            event = parse_progress_line(text, estimator)
                            if event is None:
                                progress_event_counts["ignored_json_candidates"] += 1
                            else:
                                progress_event_counts["valid_progress_events"] += 1
                                progress_state.update({k: v for k, v in event.items() if k != "raw_progress_event"})
                        if event is not None:
                            progress_log.write(json.dumps(event, ensure_ascii=False, separators=(",", ":")) + "\n")
                            progress_log.flush()
                            continue
                        # Preserve non-progress JSON or malformed lines verbatim for diagnostics.
                        stderr_log.write(text)
                        stderr_log.flush()
                        continue
                stderr_log.write(text)
                stderr_log.flush()

        readers: list[threading.Thread] = []
        if args.mode == "jsonl":
            assert process.stdout is not None and process.stderr is not None
            readers = [
                threading.Thread(target=drain_stdout, name="czkawka-stdout-reader", daemon=True),
                threading.Thread(target=drain_stderr, name="czkawka-progress-reader", daemon=True),
            ]
            for reader in readers:
                reader.start()

        metrics_path = run_dir / "metrics.csv"
        next_sample = 0.0
        status = "running"
        try:
            while process.poll() is None:
                now = time.monotonic()
                if now >= next_sample:
                    disk_free = shutil.disk_usage(root).free
                    proc = process_metrics(process.pid)
                    with progress_lock:
                        if args.mode == "jsonl":
                            progress_state.update(estimator.snapshot(now))
                        progress = dict(progress_state)
                        progress.update(progress_event_counts)
                        progress["progress_stream_status"] = progress_stream_status(args.mode, progress_event_counts)
                    result_bytes = result_path.stat().st_size if result_path.exists() else 0
                    data = {
                        "timestamp_utc": utc_now(),
                        "elapsed_seconds": round(now - start, 1),
                        "status": status,
                        "engine_pid": process.pid,
                        **proc,
                        "available_ram_bytes": available_ram_bytes(),
                        "root_free_bytes": disk_free,
                        "result_json_bytes": result_bytes,
                        **progress,
                    }
                    append_csv(metrics_path, data)
                    write_json_atomic(run_dir / "status.json", data)
                    next_sample = now + args.interval
                    if disk_free < int(args.minimum_free_gib * (1024**3)):
                        status = "stopped_low_disk_space"
                        stop_for_low_space(process, run_dir)
                        break
                time.sleep(min(0.5, args.interval))
        except KeyboardInterrupt:
            status = "interrupted_by_user"
            stop_child(process)

        exit_code = process.wait()
        for reader in readers:
            reader.join(timeout=10)
        final_status = "completed" if exit_code == 0 else "failed_or_incomplete"
        if status == "stopped_low_disk_space":
            final_status = status
        elif status == "interrupted_by_user":
            final_status = status
        json_valid = False
        json_error = None
        if result_path.exists() and result_path.stat().st_size:
            try:
                with result_path.open("r", encoding="utf-8-sig") as result_file:
                    json.load(result_file)
                json_valid = True
            except (OSError, json.JSONDecodeError) as exc:
                json_error = str(exc)
                if final_status == "completed":
                    final_status = "failed_or_incomplete"
        if final_status == "completed" and not json_valid:
            final_status = "failed_or_incomplete"
            json_error = json_error or "Czkawka exited successfully but did not produce a non-empty valid JSON result file."
        final_time = time.monotonic()
        final_data = {
            "timestamp_utc": utc_now(),
            "elapsed_seconds": round(final_time - start, 1),
            "status": final_status,
            "engine_pid": process.pid,
            **process_metrics(process.pid),
            "available_ram_bytes": available_ram_bytes(),
            "root_free_bytes": shutil.disk_usage(root).free,
            "result_json_bytes": result_path.stat().st_size if result_path.exists() else 0,
        }
        with progress_lock:
            if args.mode == "jsonl":
                progress_state.update(estimator.snapshot(final_time))
                if progress_event_counts["valid_progress_events"] == 0:
                    progress_state.update({
                        "progress_stage": None,
                        "progress_state": "unavailable",
                        "progress_unit": None,
                        "progress_checked": None,
                        "progress_total": None,
                        "stage_progress_percent": None,
                        "progress_rate_per_second": None,
                        "stage_eta_seconds": None,
                        "overall_progress_percent": None,
                    })
                if final_status == "completed":
                    progress_state.update({
                        "progress_stage": "scan complete",
                        "progress_state": "completed",
                        "progress_unit": None,
                        "progress_checked": None,
                        "progress_total": None,
                        "stage_progress_percent": None,
                        "progress_rate_per_second": None,
                        "stage_eta_seconds": 0,
                        "overall_progress_percent": 100,
                    })
                progress_state["progress_stream_status"] = progress_stream_status(args.mode, progress_event_counts)
            final_data.update(progress_state)
            final_data.update(progress_event_counts)
        append_csv(metrics_path, final_data)
        write_json_atomic(run_dir / "status.json", final_data)
        command_record.update({
            "finished_utc": utc_now(),
            "duration_seconds": round(time.monotonic() - start, 1),
            "status": final_status,
            "engine_exit_code": exit_code,
            "result_bytes": result_path.stat().st_size if result_path.exists() else 0,
            "result_json_valid": json_valid,
            "result_json_error": json_error,
            "progress_event_counts": dict(progress_event_counts),
        })
        if args.mode == "jsonl":
            warnings = []
            if progress_event_counts["valid_progress_events"] == 0:
                warnings.append("No valid JSON progress events were received; scan result status is independent.")
            if progress_event_counts["ignored_json_candidates"] > 0:
                warnings.append(f"Ignored {progress_event_counts['ignored_json_candidates']} JSON-looking stderr line(s) that failed the progress schema.")
            if warnings:
                command_record["progress_warnings"] = warnings
        write_json_atomic(run_dir / "run.json", command_record)
        print(f"Run status: {final_status}; exit code: {exit_code}; run directory: {run_dir}", flush=True)
        if args.mode == "terminal":
            print("Terminal mode used; Czkawka's stage bar can render in a TTY. Numeric ETA is unavailable in this mode.", flush=True)
        return 0 if final_status == "completed" else 1
    finally:
        stdout_log.close()
        stderr_log.close()
        progress_log.close()


def format_duration(seconds: Any) -> str:
    if not isinstance(seconds, (int, float)) or not math.isfinite(seconds):
        return "estimating"
    total = max(0, int(seconds))
    days, remainder = divmod(total, 86400)
    hours, remainder = divmod(remainder, 3600)
    minutes, secs = divmod(remainder, 60)
    return f"{days}d {hours:02d}:{minutes:02d}:{secs:02d}" if days else f"{hours:02d}:{minutes:02d}:{secs:02d}"


def format_eta(seconds: Any) -> str:
    if not isinstance(seconds, (int, float)) or not math.isfinite(seconds):
        return "estimating"
    total = max(1, int(math.ceil(seconds)))
    if total < 60:
        return f"about {total} sec"
    if total < 3600:
        minutes = max(1, round(total / 60))
        return f"about {minutes} min"
    if total < 86400:
        rounded_minutes = max(60, round(total / 300) * 5)
        hours, minutes = divmod(rounded_minutes, 60)
        parts = [f"{hours} hr"]
        if minutes:
            parts.append(f"{minutes} min")
        return "about " + " ".join(parts)
    rounded_hours = max(24, round(total / 3600))
    days, hours = divmod(rounded_hours, 24)
    parts = [f"{days} day" if days == 1 else f"{days} days"]
    if hours:
        parts.append(f"{hours} hr")
    return "about " + " ".join(parts)


def watch_run(run_dir: Path, interval: float) -> int:
    if interval <= 0:
        raise ValueError("watch interval must be positive")
    status_file = run_dir / "status.json"
    previous_token: str | None = None
    while True:
        try:
            data = json.loads(status_file.read_text(encoding="utf-8-sig"))
            token = json.dumps(data, sort_keys=True)
            if token != previous_token:
                stage = data.get("progress_stage") or data.get("progress_state") or "progress unavailable"
                percent = data.get("stage_progress_percent")
                rate = data.get("progress_rate_per_second")
                unit = data.get("progress_unit")
                progress_state = data.get("progress_state", "unavailable")
                progress = (
                    f"{percent:.1f}% ({data.get('progress_checked')}/{data.get('progress_total')} {unit})"
                    if isinstance(percent, (float, int)) and unit
                    else str(progress_state)
                )
                eta_seconds = data.get("stage_eta_seconds")
                if isinstance(rate, (float, int)) and unit:
                    rate_text = f"{rate} {unit}/s"
                elif progress_state in ("indeterminate", "completed", "awaiting_stage_transition"):
                    rate_text = "not applicable"
                elif progress_state == "stale":
                    rate_text = "stale"
                else:
                    rate_text = "warming up"
                if progress_state == "completed":
                    eta_text = "complete"
                elif isinstance(eta_seconds, (int, float)):
                    eta_text = format_eta(eta_seconds)
                elif progress_state == "indeterminate":
                    eta_text = "unavailable (indeterminate stage)"
                elif progress_state == "stale":
                    eta_text = "unavailable (no recent progress)"
                elif progress_state == "awaiting_stage_transition":
                    eta_text = "waiting for next stage"
                elif progress_state == "warming_up":
                    eta_text = "warming up"
                else:
                    eta_text = "unavailable"
                print(
                    f"[{data.get('timestamp_utc')}] {str(data.get('status','unknown')).upper()} | "
                    f"elapsed {format_duration(data.get('elapsed_seconds'))} | "
                    f"stage {stage} | {progress} | ETA {eta_text} "
                    f"(rate {rate_text}) | CPU {data.get('engine_cpu_seconds')}s | "
                    f"RAM private {data.get('engine_private_bytes')} bytes | "
                    f"available RAM {data.get('available_ram_bytes')} bytes | "
                    f"root free {data.get('root_free_bytes')} bytes | "
                    f"result {data.get('result_json_bytes')} bytes | "
                    f"progress events {data.get('valid_progress_events', 0)} valid / "
                    f"{data.get('ignored_json_candidates', 0)} ignored",
                    flush=True,
                )
                previous_token = token
                if data.get("status") not in ("running", "starting"):
                    return 0 if data.get("status") == "completed" else 1
        except FileNotFoundError:
            print(f"Waiting for {status_file}", flush=True)
        except (OSError, json.JSONDecodeError) as exc:
            print(f"Status read warning: {exc}; retrying", file=sys.stderr, flush=True)
        time.sleep(interval)


def main() -> int:
    args = parser().parse_args()
    try:
        if args.command == "run":
            return run_scan(args)
        return watch_run(args.run_dir.resolve(), args.interval)
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("Watcher/launcher interrupted. Czkawka may receive console break; inspect run.json before resuming.", file=sys.stderr)
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
