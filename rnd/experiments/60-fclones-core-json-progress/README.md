# Experiment 60 — FClones core JSON and live resource metrics

This experiment prepares a Rust wrapper over FClones 0.35.0. It uses the library API so stage counters can be streamed as JSON Lines while the scan runs. Results are written as FClones JSON; live scan events go to `progress.jsonl`; process and system resource samples go to `metrics.jsonl`.

## Research-based choices

- `group_files` performs the read-only duplicate grouping operation. The wrapper does not call `remove`, `link`, or `dedupe`.
- Hash function is pinned to BLAKE3. The wrapper requires FClones' `--hash-fn blake3` option.
- Hidden paths and ignore-file matches are included (`hidden = true`, `no_ignore = true`).
- Minimum size is set to zero bytes so empty-file duplicates are not silently filtered out.
- Hash caching stays off (`cache = false`) so this run is independent of prior cache state.
- FClones chooses per-device parallelism by default. The CLI can override this with its documented `--threads` option.
- Hard-linked paths are included via `match_links = true` to match the Czkawka wrapper's path-membership behavior. The JSON should be interpreted as duplicate paths, not a guaranteed reclaimable-byte amount.
- The output directory is excluded from the requested scan roots.

The second research pass checked the official FClones v0.35.0 options and API: `--hash-fn`, `--format json`, `--hidden`, `--no-ignore`, `--threads`, `--exclude`, `--cache`, and `--min`. The built wrapper's `--help` output confirms the parsed flag spellings and values. The library exposes `GroupConfig`, `group_files`, `write_report`, `Log`, `ProgressBarLength`, and `ProgressTracker`. `GroupConfig` is flattened into the wrapper CLI so FClones parses its own flags rather than relying on hand-built argument strings.

## Outputs

- `results.json` — final duplicate groups in FClones JSON format.
- `progress.jsonl` — per-stage counters and stage percentage; unknown-length stages remain indeterminate.
- `metrics.jsonl` — per-process CPU percent, normalized CPU percent, working set, virtual memory, cumulative and interval I/O bytes, system CPU, and system memory.

CPU percentage may exceed 100% when multiple cores are busy. On Windows, process I/O counters represent OS-reported process I/O, not necessarily physical disk reads because file-system cache can satisfy reads.

## Separate basic UI

The `ui/` folder is an independent GUI experiment. It launches this CLI as a child process and reads its JSONL files once per second. Cancel stops the child process; the worker only scans and writes output, so stopping it cannot delete or alter scanned files. This UI is not integrated into the Dedup application.

## Build status

The CLI wrapper builds in release mode. Its `--help` output was inspected to verify the accepted FClones flags. The separate eframe UI builds in release mode with stable Rust 1.100.1 and eframe 0.37.0. Its refresh interval is one second.

## Run records

- Generated validation on 2026-11-30 found the expected three SHA-256 duplicate groups, including the empty-file pair. It also exposed an output-folder exclusion mismatch on Windows; the pattern was corrected to use native separators and the normalized Windows path. A rerun confirmed the wrapper's progress and metrics files were excluded from its own scan.
- The full-C read-only scan in `runs/full-c-20261130-094500/` completed in 4,613.451 seconds with 206,495 groups and 668 warnings. The 329,694,753-byte result JSON is valid; its SHA-256 is recorded in the run's comparison summary. Access-denied and sharing-violation warnings remain, so complete C: coverage is not established.
