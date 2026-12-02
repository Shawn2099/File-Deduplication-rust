# Experiment 61 — Czkawka and FClones resource comparison

## Scope

A user-authorized, ad hoc benchmark of the existing Rust wrappers on one generated corpus. This is outside the pending suite harnesses and does not close Phase 5 experiments 39 or 40.

The retained corpus contains 20,000 4 KiB files (78.125 MiB total): 100 exact duplicate pairs and 19,800 unique controls. Each engine ran with BLAKE3, engine cache disabled, and a four-thread setting. Runs were sequential, outputs were stored outside the corpus, and an independent SHA-256 manifest was used to verify group membership. The corpus was rehashed after all runs and remained unchanged.

## Results

All 8 scans reported exactly the 100 expected groups, with no warnings or errors. Three later warm repeats per engine produced these medians:

| Engine | Elapsed | Process CPU | Peak working set | Process I/O reads |
|---|---:|---:|---:|---:|
| Czkawka 12.0.2 | 2.908 s | 1.922 s | 23.2 MB | 60.6 MB |
| FClones 0.35.0 | 3.909 s | 11.266 s | 19.8 MB | 82.7 MB |

The first Czkawka pass took 109.655 seconds, while the following FClones pass took 2.911 seconds. Later Czkawka passes took about 2.9 seconds. This indicates a strong first-pass/cache or system-state effect, so the initial pair was excluded from the warm-repeat comparison. Process I/O counters are OS-reported bytes, not physical disk throughput.

These small-file warm-cache results are descriptive. They do not choose an overall engine: no cold-cache control, large-file workload, storage-device comparison, or thread-scaling benchmark was run here. The Phase 5 100K-file and 4 GiB harnesses remain pending under the suite gate.

## Artifacts

- `run-20261130-20k/manifest.json`: independent SHA-256 corpus manifest.
- `run-20261130-20k/benchmark-summary.json`: detailed per-run metrics and aggregate summary.
- `run-20261130-20k/runs/`: results, progress, and resource samples for each run.
- `Run-Benchmark.py`, `Run-RepeatPair.py`, `Run-Warm-Repeats.py`: execution and sampling scripts.
- `Summarize-Benchmark.py`: post-run integrity check and aggregation.
