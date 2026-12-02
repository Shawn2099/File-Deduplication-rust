# Experiment 57 — Full C: scan for Windows/system duplicates

## Purpose

Determine whether Czkawka `HASH`/BLAKE3 reports exact duplicate groups containing Windows or other protected system paths when given the entire `C:\` root on the development Windows 11 host and the Windows Server 2016 trial box.

This is a read-only exploratory experiment. It does not authorize deletion, movement, quarantine, or modification of any scanned file. It does not by itself change the proposed V1 default of scanning user-data locations only.

## Method

- Scan root: entire `C:\` on each host.
- Engine: workspace Czkawka CLI 12.0.2, binary SHA-256 `EB7C2009D2DD49CF5202ACBD65370CAECE0A3F819B9515E727CEDB1EC088ED1A`.
- The first diagnostic attempt used `dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 2 -H -C <unique-output.json> -N -W`. It ran 50m10s without creating a result JSON and is incomplete.
- The production-profile retry uses `dup -d C:\ -m 1 -s HASH -t BLAKE3 -T 0 -p <unique-pretty-output.json> -N -W`, with cache enabled through a stable test-owned `CZKAWKA_CACHE_PATH`. This matches the project engine recommendation for hash mode, threshold, threads, cache and pretty JSON.
- Results will be filtered to groups containing protected-system paths; non-system file paths will not be copied into the summary.
- No `-D`, `-Q`, `-y`, or other destructive option is used.

## Hosts

- Development host: Windows 11, version 26H2, build 26300.9974; C: NTFS, 238,892,871,680 bytes total and 3,311,562,752 bytes free before the scan.
- Trial box: `innovizta-server`, Windows Server 2016 Standard, build 14393.5125; C: NTFS, 1,570,307,567,616 bytes total and 1,427,831,033,856 bytes free before the scan.

Microsoft lists build 26300.9974 under Windows 11 version 26H2 in its [Windows 11 release information](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information). The workstation registry's `ProductName` string still says Windows 10 Home; the build and release record are used to identify the OS.

## Results

Windows 11 produced a 204,207,885-byte JSON file that parses successfully, but the production run finalized as `failed_or_incomplete` after 4,985 seconds with no confirmed engine exit code. Read-only parsing found 161,185 duplicate groups and 662,926 file entries. At least 7,105 groups include a path under `C:\Windows\`; 95 groups include both a `C:\Windows\` path and a `C:\Users\` path. These are candidates in the emitted output, not proof that the full C: scan completed. See `win11/production-run-20261129-223243/analysis-summary.json` for counts by location and the result SHA-256.

Windows Server 2016 is still pending/unknown. The raw Windows 11 JSON is retained for later review and contains private user paths; do not share it. The filtered summary script has not been run on this incomplete result. Preserve the raw output and do not treat the observed counts as a complete census.

### Product implication

This Windows 11 output demonstrates that a full `C:\` scan can return exact-duplicate candidates in Windows and application directories. It also contains 95 observed groups spanning both `C:\Windows\` and `C:\Users\`. A hash match alone does not establish that a system copy is safe to remove or that either path is user data. V1 should keep its read-only rule, default to user data locations, exclude protected operating-system/application locations from ordinary results and recoverable-space totals, and label protected paths if a user explicitly includes them. The run is unverified, so these are safety findings from observed candidates, not exhaustive prevalence estimates.

Use `Filter-SystemGroups.ps1` after a scan completes. It records aggregate counts for all duplicate groups but includes paths only for Windows/protected system members; for any other group members it records a count, not their paths. The current Windows 11 output has not been passed through this script because the run did not complete verifiably and its metadata must remain accurately labeled.

## Persistent Windows 11 monitor

`Start-Win11-FullC-Monitored.ps1` is the original diagnostic profile. `Restart-Win11-FullC-Production.ps1` finalizes that attempt and starts the production profile through a user-level Windows Task Scheduler task, so the worker survives the Codex shell/chat process. Run the restart script from the same signed-in PowerShell session, without elevation. The production launcher checks available C: space before starting and stops the engine below a 2 GiB reserve. The current run and its exact status are tracked in `PENDING.md`.

Production run outputs include `launch.json`, `run.json`, `status.json`, `metrics.csv`, `stdout.txt`, `stderr.txt`, and `full-c-pretty.json`. After a successful scan, JSON validation and system-path filtering also write `system-groups.json` and `filter-summary.txt`. Metrics include elapsed time, engine CPU, working set/private memory/thread count, estimated system CPU, available/total RAM, C: free space, and result size. System CPU is approximate; disk I/O rates are unavailable because performance counters are blocked in this environment.

`Run-TaskWorker.ps1` dispatches the original diagnostic worker. The production worker reads `production-task-worker-config.json` and removes its one-time scheduled task after it saves the final state. Its short scheduler action stays below Windows' 261-character `/TR` limit.

## Near-live Python watcher

`Watch-Production-Scan.py` uses only the Python standard library. It follows `run.json`, `status.json`, and `metrics.csv`, prints each fresh 15-second monitor sample, and appends `python-watch.jsonl` plus a readable `python-watch-live.log` in the run folder. It reports recorded CPU, memory, available RAM, C: free space, JSON size, cache size, elapsed time, and whether monitor data is stale. Czkawka does not expose bytes-scanned or percentage progress. Press Ctrl+C to stop only the Python watcher; the scheduled scan and its own CSV/JSON monitoring continue. The watcher exits when the scan reaches a final state.

Example:

```powershell
python -u "C:\Dedup-Development\experiments\57-full-c-system-scan\Watch-Production-Scan.py" --run-dir "C:\Dedup-Development\experiments\57-full-c-system-scan\win11\production-run-20261129-223243"
```
