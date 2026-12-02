# Experiment 01–10 index and evidence status

Target binary: Czkawka CLI 12.0.2, SHA-256 `EB7C2009D2DD49CF5202ACBD65370CAECE0A3F819B9515E727CEDB1EC088ED1A`. All active scan inputs were generated test data. The experiments only find and verify; no deletion or modification operation was invoked. Legacy runner resets are now guarded against existing paths, and the large-file runner no longer deletes its generated corpus.

| # | Question | Verified result | Remaining limit |
|---:|---|---|---|
| 01 | Basic content detection and minimum size | Four expected groups/nine files with `-m 1`; default minimum reported one group/three files. | Historical README counts were stale; revalidation supersedes them. |
| 02 | HASH versus approximate modes and false positives | SHA-256-ground-truth group found only by HASH. SIZE had two mixed-content groups; NAME and SIZE_NAME each had one. | Empty-file duplication is outside `dup`'s accepted `-m` range. |
| 03 | Multiple roots / apparent drives | Clean scan of three generated roots found one three-file group. | All roots were on physical C:. No physical multi-volume conclusion. |
| 04 | Large files | Generated 64 and 256 MiB pairs independently SHA-256 verified; each reported as one BLAKE3 group. | Only 640 MiB total in revalidation; OS file cache was uncontrolled. Legacy larger dataset was deleted by the original script and cannot be rechecked. |
| 05 | Cache persistence and correctness | Five warm-cache and five disabled-cache results all matched 19 SHA-256 groups after a modification and new-file addition. | Warm median 0.169 s vs disabled 0.150 s on a 12.7 MB set; no speedup shown. |
| 06 | Traversal and exclusions | Recursive/nonrecursive, `-e`, `-P tmp`, `-P .tmp`, and wildcard `-E` all behaved as expected after fixing a case-insensitive PowerShell harness bug. | Original first-pass summary contained a malformed `-P` invocation; corrected results are in `revalidation3/`. |
| 07 | JSON/text outputs and attributes | `-C` compact and `-p` pretty were equivalent; JSON fields and file sizes/timestamps/hashes were checked. | Schema is for version 12.0.2 only. |
| 08 | Concurrent and interrupted scans | Three concurrent runs exited 0 with identical parseable results and separate caches. Early termination left no JSON file. | No proof about late-stage partial JSON. |
| 09 | Error/permission behavior | Missing scan root and missing output parent both returned exit 0 but emitted critical errors; invalid output had no JSON. | Deny ACL failed to block reads; true access-denied traversal unverified. |
| 10 | Scale and thread limit | 5,000 files / 20.48 MB: all 100 expected groups and 200 files found across T=0/1/2/4; zero false positives. | One trial per thread count; no statistical winner. |

## Experimental decision

The evidence supports `HASH` + `BLAKE3` + explicit `-m 1` for verified duplicate discovery. `SIZE`, `NAME`, and `SIZE_NAME` are unsuitable as final duplicate confirmation because they group distinct content. Use `-T 0` as the initial throughput setting; measured thread differences were small and single-trial. Keep Czkawka cache enabled by default for repeated scans, but omit `-u` from the default profile until a larger repeated-scan benchmark demonstrates a gain. Validate every group independently using SHA-256 and filesystem checks. Dedup V1 remains read-only.

These experiments establish a strong baseline for this host and generated corpus, not a universal performance optimum. A production-scale benchmark should add more randomized repetitions, a realistic file-count/size distribution, and multiple storage devices before selecting cache/thread policy for all machines.

Detailed per-experiment notes are in `experiments/01-basic-detection/README.md` through `experiments/10-large-scale-stress-test/README.md`. Machine-readable inventory of all 200 verified duplicate members: [experiment 10 JSON inventory](../experiments/10-large-scale-stress-test/revalidation2/duplicate-inventory.json) and [CSV](../experiments/10-large-scale-stress-test/revalidation2/duplicate-inventory.csv).
