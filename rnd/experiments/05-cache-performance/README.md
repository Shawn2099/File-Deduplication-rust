# Experiment 05 — Cache persistence, correctness, and timing

The original 40-file run found cache reuse was correct for a modified file and a newly added duplicate, but its one cold/warm timing ratio (`0.78`) meant the nominal warm run was slower. One later run took 7.392 s, making its single-shot timing unsuitable for a speedup claim.

The revalidation uses the preserved generated corpus (41 files, 12,681,001 bytes), computes SHA-256 ground truth, primes the cache, then interleaves five cache-disabled (`-H`) and five cache-enabled (`-u`) scans. Every scan produced the same 19 groups as the non-empty SHA-256 ground truth. Cache files persisted across processes. Warm-cache median was 0.169 s; disabled-cache median was 0.150 s. This small fixture shows no measured speedup; do not choose a cache policy from it as a general performance result.

Raw outputs, commands, cache files, and metrics are preserved in `revalidation/`. Existing changes to generated test data from the original run are part of that run's corpus and were not reverted.
