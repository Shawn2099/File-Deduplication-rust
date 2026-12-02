# Phase 2 item 15 — cache options and persistence

## State

Harness built and audited; **not run**. It must wait until the complete test suite is built and the user authorizes the test run.

## Question

Do default cache, explicit cached-file/prehash thresholds, and prehash-cache scans preserve the same duplicate membership across process runs at threshold boundary sizes?

## Planned cases

Generated duplicate pairs are exactly 257,143, 257,144 and 257,145 bytes, matching below/at/above the installed reference's 257,144-byte defaults for `-c` and `-Z`. The script checks the executable's `dup --help` for the options before using them. It runs cache-disabled, default-cache, custom-threshold, and `-u` prehash combinations with separate cache directories. Every output is compared against an independent SHA-256 manifest. It validates unique group/path membership, size and BLAKE3 consistency, result bytes/hash, and cache filenames/sizes/timestamps. One warm repeat checks persistence across processes; elapsed times are recorded as observations only.

The CLI cache artifacts are opaque in this harness. Cache file metadata and output membership can be compared, but file size alone must not be described as proof that a specific boundary-sized member was stored in a cache entry.

No source files outside this generated fixture are touched. No destructive engine flags are used. The script requires `-RunAfterSuiteBuild` as a guard and is not executed yet.
