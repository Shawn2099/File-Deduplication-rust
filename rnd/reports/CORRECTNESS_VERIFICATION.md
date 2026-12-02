# Independent correctness verification

## Scope and evidence

The controlled generated corpus and raw runs are in [`experiments/11-flag-correctness`](../experiments/11-flag-correctness). The generator is `Run-Lab.ps1`; its inventory of every file's byte length and independent SHA-256 is `sha256-ground-truth.json`. Czkawka JSON for the BLAKE3 run is `raw/algorithm-BLAKE3.json`. The 01–10 follow-up experiments and their evidence status are indexed in [EXPERIMENT_01_10_INDEX.md](EXPERIMENT_01_10_INDEX.md).

The SHA-256 manifest was computed with Windows PowerShell `Get-FileHash -Algorithm SHA256`, independently of Czkawka. Comparison is by exact path membership of SHA-256-equivalent sets, not by comparing SHA-256 digest text to BLAKE3 digest text.

Machine-readable comparison is [`sha256-comparison-summary.json`](../experiments/11-flag-correctness/sha256-comparison-summary.json); the hash/thread repeated-membership comparison is [`membership-consistency.json`](../experiments/11-flag-correctness/membership-consistency.json). The interruption command and outcome are in [`interrupt-probe.json`](../experiments/11-flag-correctness/interrupt-probe.json).

## Results

- Three identical payload copies with different names/extensions plus three additional identical copies in a filter fixture were grouped together; the generated same-size/different-content control did not join them.
- A second duplicate set of 300,000-byte files and exact boundary pairs of 1, 8, 8191, 8192, and 8193 bytes were reported as separate groups.
- At `-m 1`, BLAKE3 reported seven groups/eighteen entries; SHA-256 ground truth has eight duplicate sets when including the empty pair. All seven non-empty sets matched by member path, and the empty pair was omitted because `-m 0` is rejected and all valid tested minima are positive. This verifies the `dup` limitation for empty-file duplicates.
- Minimum thresholds are inclusive: a generated N-byte duplicate pair appears at `-m N` and disappears at `-m N+1` for the tested boundaries. At 8192, the 8191-byte pair is absent while 8192 and 8193 are present.
- No false-positive group appeared. All reported file sizes matched the generated files and BLAKE3 was uniform within each group. The seven duplicate groups had identical path membership across BLAKE3/CRC32/XXH3 and thread counts 0/1/2/8.
- Modified files had distinct sizes (1,600 and 1,585 bytes) and were not grouped. A same-size/different-content control was also not falsely grouped. A modified same-size file pair is not separately represented; hash equality semantics follow content hashes, but that exact mutation case remains untested.
- Experiment 01 independently reported all four expected duplicate groups and zero false positives, including a same-size/different-content control and different directory depth.
- JSON with `-N` produced valid JSON and suppressed result listings. A quiet `-H` run had empty stdout, while cache/concurrency runs still emitted cache-status messages; console+JSON emitted readable results.
- An interruption probe scanned 49 generated files totaling 205,520,896 bytes and killed the process after 150 ms while it was still running. The harness collected no exit code and no JSON file existed at that point. This demonstrates that early interruption can leave no output; it does not prove later interruptions cannot leave partial output. Any interrupted run remains untrusted.

## Unavailable cases

- The user described a `D:` workspace, but the active workspace is `C:\Dedup-Development`; D: was inaccessible for generated test data. The cross-root experiments used only C:. Physical cross-volume scanning could not be verified.
- Hard-link creation returned Access denied. Symbolic-link creation returned “Administrator privilege required”. The default and `-L` scans ran, but without actual links these runs do not verify link handling.
- No original files were used. Link attempts targeted generated data only. No destructive flag was used.

## Result-integrity checks for an integrating caller

Accept a scan only after process exit is collected, exit status is classified (0 completed; 11 completed with findings unless `-W`; other nonzero as failure), and the JSON parses fully. Validate each path exists and is inside an approved scan root, actual file size equals JSON size, every group has at least two distinct paths, paths do not repeat within/across groups, and hashes agree within a group. Recompute SHA-256 or another independent digest before any irreversible action. A JSON artifact left by a killed process may be stale or partial; write each run to a new unique path and ignore it unless the process reached a recognized completed state.
