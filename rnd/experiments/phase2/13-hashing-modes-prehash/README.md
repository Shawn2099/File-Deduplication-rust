# Phase 2 item 13 — hashing and prehash-cache behavior

## State

Harness built and audited; **not run**. The user requested that all remaining experiment tests be built first and executed only after the suite is complete.

## Question

Do scans with prehash caching (`-u`) return the same exact duplicate groups as fresh scans, including after a same-size content change and after a new duplicate is added?

## Planned fixture and cases

The script creates only a new generated fixture under this experiment folder. It contains a 512 KiB identical pair (above the documented default prehash threshold), a 64 KiB identical pair, two equal-size different-content controls, and a third identical pair used to test stale cache entries.

Planned scan sequence:

1. Fresh cache-disabled baseline (`-H`).
2. Standard persistent cache without `-u`.
3. Prehash cache (`-u`) with a fresh cache, followed by a warm repeat.
4. Change one generated duplicate's content while preserving its size and original last-write timestamp; compare warm `-u` and fresh `-H` outputs to updated SHA-256 ground truth. Preserving the timestamp makes stale-cache invalidation stricter.
5. Add a new generated copy; verify the warm `-u` scan includes it.

Every output path is unique. The script records command arguments, stdout, stderr, exit codes, elapsed times, cache files and JSON. It compares sorted path membership against a separately computed SHA-256 manifest. Timings are observations only and are not a benchmark conclusion.

The `-u`, `-H`, and JSON output options were checked against the installed Czkawka CLI reference. The script also verifies the installed `dup --help` output before running. It validates group hashes/sizes, existing paths, and unique membership against independent SHA-256 ground truth. It uses no delete, move, trash or link options.

## Run gate

Do not execute this script until the remaining suite harnesses are complete and the user asks to run them. The required `-RunAfterSuiteBuild` switch is a guard against accidental early execution.
