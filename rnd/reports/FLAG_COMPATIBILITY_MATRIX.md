# CLI flag compatibility matrix

Target: installed Czkawka CLI 12.0.2, Windows. The exact runtime commands and per-run exit codes are in [`experiments/11-flag-correctness/run-matrix.json`](../experiments/11-flag-correctness/run-matrix.json); command stdout/stderr and JSON are in that folder's `raw/`. Help inventory is in [`CLI_FLAG_REFERENCE.md`](CLI_FLAG_REFERENCE.md).

| Area | Verified inputs | Observed result |
|---|---|---|
| Hash type | `BLAKE3`, `CRC32`, `XXH3` | All accepted, exit 0 with `-W`; same duplicate membership on generated files. |
| Unsupported hash | `SHA256` | Rejected with parser error listing exactly BLAKE3, CRC32, XXH3; exit 2; no JSON. |
| Minimum size | 0, 1, 8, 9, 8191, 8192, 8193 | 0 rejected (exit 2); positive thresholds accepted. Exact duplicate pairs at 1, 8, 8191, 8192, and 8193 bytes verify inclusive minimum semantics: `-m N` reports N-byte pairs, and `-m N+1` excludes them. |
| Cache | default cache, `-u`, repeated `-u`, `-H` | All runs complete. Cache files persist in the configured cache directory; names include `cache_duplicates_Blake3_120.bin` and `cache_duplicates_Blake3_prehash_120.bin`. `-H` bypasses cache. The small corpus does not establish a statistically meaningful speedup. |
| Threads | `-T 0`, `1`, `2`, `8` | All accepted, exit 0, same result membership. `0` means all available threads per help/log. |
| Directory exclusion | `-e <generated excluded-dir>` | Excluded subtree omitted from results. |
| Extension exclusion | `-P tmp`, `-P .tmp` | Both token forms omitted the generated `.tmp` file. |
| Allowed extension | `-x bin` | Only `.bin` candidates are included. |
| JSON formats | `-C`, `-p`, `-f` in one invocation | Compact and pretty JSON parsed identically; compact output was one line. Human text contained group sizes and paths, not full digest values. |
| JSON only | `-p ... -N` | Valid JSON file; result listing suppressed. Some messages can still appear on stdout (verified during cache/concurrent scans). |
| Console + JSON | `-p ...` | Valid JSON plus console result text. |
| Duplicate exit status | found duplicates without/with `-W` | Exit 11 without `-W`; exit 0 with `-W`. |
| No duplicates | Existing experiment 01 controls/default output | Exit 0 for completed scan with no qualifying groups. |
| Scan-root/output errors | Missing generated scan root; output path with missing parent | Both returned exit 0. Missing root emitted a critical diagnostic and `{}` JSON; missing output parent emitted an error and no JSON. Root existence and output validity must be checked in addition to exit code. |
| Concurrency | Three simultaneous scans, separate output/cache paths | All exited 0 with identical parseable group membership. |
| Large corpus | 5,000 files; `-T 0/1/2/4` | All settings found the same 100 expected SHA-256 groups. One run each; no reliable performance winner. |
| Invalid invocation | unsupported hash; `-m 0` | Exit 2 and diagnostic on stderr. |
| `-R`, `-E`, `-e`, `-P`, `NAME`, `SIZE`, `SIZE_NAME` | All runtime-tested | Traversal/exclusions in experiment 06; approximate methods in experiment 02. |
| `-r`, `-i`, `-Z`, `-c`, `-l`, `-L` | Help/default inventory only | Reference-root behavior, maximum-size cutoff, cache-size thresholds, case-sensitive name option, and actual hard-link behavior were not runtime-verified. |
| `-M` | Runtime-tested on valid generated data | Suppresses messages while results remain; do not use when console diagnostics are needed. |

The first flag matrix included a small-corpus cache probe around 1.0 s per invocation including startup. The repeated cache timing experiment is in [experiment 05](../experiments/05-cache-performance/README.md); it found no speedup at that corpus size. See `raw-output-sha256.json` for integrity hashes of experiment 11's captured raw output files.
