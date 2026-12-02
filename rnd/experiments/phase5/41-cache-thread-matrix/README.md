# Phase 5 item 41 — Repeated thread and cache matrix

## State

Harness prepared; not run. It makes its own generated corpus so each condition uses the same verified data.

## Default design

- 50 duplicate groups and 100 unique controls
- 1 MiB per file, above the documented cache threshold
- Thread settings 1, 2, 4 and 0
- Cache modes disabled (`-H`), cold (fresh path per trial), and warm (unmeasured prime followed by a measured scan)
- Three randomized rounds per condition: 36 measured scans and 12 warm-cache prime scans

Every fixture file is independently SHA-256 checked before scanning. Each measured and prime result must match all expected groups and pass path, size and BLAKE3 checks. Cache inventories retain names, sizes and timestamps; disabled mode must leave its cache directory empty, and enabled modes must create observable cache files. The script verifies Czkawka help for the exact options and records the full order, commands, JSON hashes, exit codes, elapsed time, process CPU, peak working set, cache inventory, median, range and spread.

## Procedure after the suite is built

1. `Run-Experiment41.ps1 -Mode Prepare -RunAfterSuiteBuild`
2. `Run-Experiment41.ps1 -Mode Scan -RunId <printed-id> -RunAfterSuiteBuild`

Windows filesystem cache state is uncontrolled. Results describe this host and dataset; they do not establish a universal optimal thread count or cache mode. Generated data and run evidence are retained; no cleanup is automated.
