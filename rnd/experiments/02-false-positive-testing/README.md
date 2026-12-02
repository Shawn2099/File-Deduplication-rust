# Experiment 02 — Search-method correctness and false positives

Generated corpus: 10 files, 16,521 bytes. Independent SHA-256 inventory and four method runs are in `revalidation/`.

| Search method | Groups | Exact non-empty SHA group found | Mixed-content groups |
|---|---:|---:|---:|
| `HASH` | 1 | 1 | 0 |
| `SIZE` | 2 | 0 | 2 |
| `NAME` | 1 | 0 | 1 |
| `SIZE_NAME` | 1 | 0 | 1 |

`HASH` found the 3-file, 4,096-byte cross-extension duplicate group. Empty files were not reported at `-m 1`. `SIZE` groups same-sized unrelated controls; `NAME` and `SIZE_NAME` falsely group different-content `report.txt` files with the same basename and size. This is direct evidence to use `HASH` for duplicate confirmation.

See `revalidation/search-method-comparison.json`, `sha256-ground-truth.json`, and each raw JSON output. Stale exit-2 command attempts in the original `commands.txt` are failed argument invocations; the successful run is the last line. They are not counted as detection results.
