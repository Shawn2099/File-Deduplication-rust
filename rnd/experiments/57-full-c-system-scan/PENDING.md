# Full-C scan status

## Windows 11

The current monitored, read-only full-C production-profile scan was launched by the user through Windows PowerShell and Windows Task Scheduler at 22:32 local time on 2026-11-29. It is independent of the Codex shell/chat process.

- Run folder: `experiments/57-full-c-system-scan/win11/run-20261129-213948/`
- The user stopped PID 22976 to retry. Its monitor finalized the run as `failed_or_incomplete` at 22:29:59 local after 3,009.9 seconds (50m10s); no result JSON was produced. The attempt is preserved in `win11/run-20261129-213948/`.
- An initial production-profile launch failed before starting because Windows rejected the long Task Scheduler `/TR` command. The launcher was shortened to a 163-character task action that reads settings from a per-launch config file.
- Current production run: `win11/production-run-20261129-223243/`; task `Dedup-FullC-Production-20261129-223243`; Czkawka PID 25392. The launch manifest confirms `-T 0`, pretty JSON via `-p`, cache enabled at `win11/production-cache`, and no destructive options.
- Latest sample at 23:04 local: `running`, elapsed 1,884 seconds; process CPU 609.42 seconds; 12 OS process threads (the Czkawka setting requested is automatic, `-T 0`; host has 8 logical processors); private memory about 1.14 GiB; available RAM about 7.24 GiB; C: free about 3.03 GiB; no result JSON yet. The Python watcher is running and appending `python-watch.jsonl` and `python-watch-live.log` in the run folder. This is superseded by the final observed state below.
- Final observed state at 23:55 local: `failed_or_incomplete` after 4,985 seconds (1h22m55s); `engine_exit_code` is null; the monitor had no confirmed engine exit code. C: free space was about 1.997 GiB. The 204,207,885-byte `full-c-pretty.json` parses as valid JSON, but this does not prove the full drive was covered. The monitor log records `FAILED_OR_INCOMPLETE`; its last Czkawka stdout lines contain access-denied and sharing-violation warnings.
- Read-only analysis of the emitted JSON found 161,185 duplicate groups / 662,926 file entries. Of those groups, 7,105 contain a path under `C:\Windows\` (16,398 Windows-directory memberships), and 95 groups include both a `C:\Windows\` path and a `C:\Users\` path. Additional category counts and the raw JSON SHA-256 are in `production-run-20261129-223243/analysis-summary.json`. Treat these as observed, potentially partial candidates—not a complete full-C census.
- The full JSON has been retained in the run folder for later review and contains private user paths. Do not share it. No original files were deleted or changed by the scan or this analysis.
- The requested exact cache inspection found `production-cache/cache_duplicates_Blake3_120.bin` (1,381,267 bytes; created/last-written 23:55:35 local) and `czkawka_cli.log` (7,141 bytes; last-written 23:55:36 local). These are in the experiment-owned cache folder; they were inspected and left in place.
- The monitor samples every 15 seconds and stops Czkawka if C: free space falls below 2 GiB.
- Results are not complete until `run.json` says `completed` and `system-groups.json` exists. The current production run does not meet that condition; its emitted JSON is syntactically valid but the scan is unverified/incomplete.

Use `analysis-summary.json` for the path-redacted aggregate. `system-groups.json` and `filter-summary.txt` have not been produced because the run is `failed_or_incomplete`. The raw pretty JSON contains private user paths and was retained for later review; do not share it. Its status, metrics and missing engine exit code remain available in `status.json`, `metrics.csv` and `run.json`.

Previous Windows 11 attempts did not produce a result JSON and are incomplete. The immediately preceding Task Scheduler scan ran for 29m56s, then stopped with no stdout/stderr, no JSON, and a missing engine exit code. Its run record is `failed_or_incomplete`; it is not a result. Earlier failed attempt artifacts remain in their timestamped folders.

## Windows Server 2016

The earlier SSH scan did not return a result. A fresh SSH status check was denied by the environment, so this host's completion state is unknown. Do not start a duplicate remote scan until the host is reachable and its existing process/output status is checked.

## Measurement and safety notes

- Production arguments: `dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 0 -p <run-folder>\full-c-pretty.json -N -W`. The launcher verifies these options against installed Czkawka 12.0.2 help.
- The scan is read-only: no delete, move, quarantine or hard-link operation is requested. Persistent cache is enabled at the Dedup-owned `win11/production-cache` path.
- Per-sample metrics include elapsed time, Czkawka CPU seconds, working set, private memory, thread count, approximate system CPU, available/total RAM, C: free space and result size. Completion records engine exit code, duration and result SHA-256; valid JSON is filtered to protected-system paths.
- System CPU is an estimate from summed process CPU time because Windows performance counters are unavailable in this environment. Disk I/O throughput is not measured.
- The local Task Scheduler task is created with the run and removed by the worker after it records its final state.
