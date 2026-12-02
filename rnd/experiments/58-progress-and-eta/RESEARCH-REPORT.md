# Experiment 58: Czkawka progress and ETA

Date: 2026-11-29

## Question

Why does the 15-second watcher not show scan percentage or ETA, and what can provide it reliably?

## Findings

The installed engine is Czkawka 12.0.2. Its release source includes a terminal progress renderer. The renderer shows a spinner for indeterminate stages and a bar based on bytes or entries when a stage has a known total. Its bar template is only `{msg} [{bar}]`; it does not include an ETA, numeric percentage, or machine-readable progress stream.

The installed `dup --help` has no `--json-progress` option. The current run is launched by a hidden scheduled worker, which starts Czkawka with standard output and standard error redirected to `stdout.txt` and `stderr.txt`. Both files are zero bytes. That launch mode does not provide an interactive terminal for the native progress display. The independent watcher can still record process and system metrics every 15 seconds, but it has no scan counters to turn into a percentage.

The upstream FAQ says the CLI has no real-time progress bar, which conflicts with the 12.0.2 source. The exact-version renderer and local launch configuration are more specific evidence for this run: the CLI has a terminal stage bar, while the scheduled redirected run does not expose it to the user. Do not assume the issue's proposed `--json-progress` option is present; it is absent from this binary and its help.

## Local evidence

Commands checked:

```powershell
.\engine\czkawka_cli.exe --version
.\engine\czkawka_cli.exe dup --help | Select-String -Pattern 'progress|json|print|thread'
Get-Content .\experiments\57-full-c-system-scan\Run-Win11-FullC-Production.ps1
```

Observed version: `czkawka 12.0.2`.

Observed help: thread, JSON-output, and print-suppression options appeared; no progress option appeared.

The worker's launch code uses `Start-Process` with `-RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath`. Current production run files `stdout.txt` and `stderr.txt` were each 0 bytes. The run's watcher continued recording 15-second metrics; at `2026-11-29T17:45:56Z` it reported RUNNING, elapsed 43:11, engine CPU 718.84 seconds, private memory about 1.28 GiB, and result JSON size 0.

The currently active full-C scan is already walking C:. No synthetic dataset was created on C: during that run, because it could enter the target scan and alter its experimental input. No second scan was started.

## Solution

### For a visible progress bar on a future run

Run the verified production command with standard streams attached to a visible console (no hidden task and no stdout/stderr redirection). The native CLI renderer can then show the current stage and a visual bar when Czkawka has a known total. Keep a separate watcher for elapsed time, CPU, memory, free space, and result/cache file sizes. The native bar does not provide a reliable ETA.

For a detached run that must survive the launcher closing, the next launcher should create a visible console in the logged-in user's session while the scheduled worker continues to write telemetry. Validate that console attachment with a small generated dataset before using it for a full C: scan; do not assume a hidden scheduled task can display terminal output.

### For numeric progress and ETA

Use Czkawka core's `ProgressData` channel, which reports the stage, entries checked/total, and bytes checked/total in hashing stages. A small pinned-version adapter can emit these events as JSON Lines; the existing Python watcher can consume them and add:

- stage name and stage-level completion percent;
- bytes or entries checked and total when available;
- smoothed recent throughput;
- remaining time for the current stage when its total and rate are meaningful;
- an explicit indeterminate/estimating state during enumeration, cache operations, and other stages without a known total.

Compute stage ETA as remaining work divided by a smoothed rate (for example an EWMA over recent samples), resetting the rate estimate on stage changes. Do not infer percentage or ETA from CPU, RAM, disk activity, or result-file size. Do not present a whole-scan ETA as precise until it has been calibrated against comparable completed scans; stage lengths and rates differ.

The upstream issue describing `--json-progress` is not sufficient evidence that the flag shipped. The current 12.0.2 binary explicitly lacks it. Prefer either a small CLI patch that emits the core progress channel as JSONL, or a small Rust adapter pinned to the same Czkawka core release. The planned Go layer can consume that JSONL stream without guessing at flags or scraping terminal escape sequences.

## Sources

- Exact 12.0.2 CLI progress renderer: <https://raw.githubusercontent.com/qarmin/czkawka/12.0.2/czkawka_cli/src/progress.rs>
- Exact 12.0.2 CLI option definitions: <https://raw.githubusercontent.com/qarmin/czkawka/12.0.2/czkawka_cli/src/commands.rs>
- Core progress channel and fields: <https://github.com/qarmin/czkawka/blob/master/instructions/Instruction_Core.md#integration-pattern>
- FAQ (conflicts with source regarding presence of a terminal bar): <https://github.com/qarmin/czkawka/blob/master/instructions/FAQ.md#cli-usage>
- Proposed JSON progress option (not present in installed binary): <https://github.com/qarmin/czkawka/issues/1847>

## Follow-up experiment before any full-disk retry

1. Generate a small isolated dataset with known duplicate pairs and nested folders.
2. Run the pinned 12.0.2 CLI attached to a visible terminal; verify the stage bar is visible and results still match the production command.
3. Build the JSONL progress adapter against the same Czkawka core version.
4. Verify progress counters are monotonic within a stage, stage transitions are identified, and ETA remains unavailable when totals are indeterminate.
5. Compare emitted duplicate groups with independent SHA-256 ground truth; confirm the scan remains read-only.
6. Only after that validation, integrate the event stream with the detached telemetry worker and test it on a non-production dataset before another full C: run.

No generated-data progress run was performed in this experiment because the full C: scan is active and the machine has no other ready fixed volume. This avoids changing the active scan's input or adding competing load.

## Runner implementation

Added `Run-Czkawka-Monitored.py` with two explicit modes:

- `terminal`: launches the verified duplicate-scan command with the current console inherited, while recording process, memory, free-space, result-size, and elapsed-time metrics. It excludes the run folder from the scan and refuses to overlap another Czkawka CLI process.
- `jsonl`: verifies a caller-supplied progress option against installed `dup --help` before scanning, then consumes JSONL events, records normalized progress, and estimates only current-stage ETA using an EWMA rate. With the current 12.0.2 engine, it must refuse to run because `--json-progress` is not advertised.

The `watch` subcommand displays status from a second PowerShell console. Usage and the expected event contract are in `experiments/58-progress-and-eta/README.md`. The runner was not executed: the full-C scan is active, the suite policy says to wait before executing new experiments, and the installed engine cannot support JSONL progress yet. Therefore visible-console rendering, the Windows telemetry APIs, low-space interruption, and ETA event parsing remain unverified on this host.
