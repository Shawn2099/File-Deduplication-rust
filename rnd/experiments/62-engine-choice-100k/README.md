# Experiment 62 — 100K-file engine resource comparison

Ad hoc, user-authorized direct runs of the existing Rust wrappers, outside the pending PowerShell suite harness. The generated corpus contains 100,000 × 4 KiB files (400 MiB payload), 500 exact duplicate pairs and 99,000 unique controls. Both engines used BLAKE3, four threads and disabled engine caches. Outputs and per-second process resource samples are under `run-20261130-100k/runs/`.

Both results matched all 500 independent SHA-256 groups with no warnings or errors. A post-run SHA-256 inventory found all 100,000 inputs unchanged.

FClones ran first: 105.472 seconds, 68.406 CPU seconds, 47.1 MB peak working set, and 409.6 MB process I/O reads. Czkawka ran second: 12.911 seconds, 12.031 CPU seconds, 88.3 MB peak working set, and 392.1 MB process I/O reads. The scan order and intervening OS file cache make this a descriptive pair, not a clean winner comparison. The first FClones wrapper completion event is preserved, but its process exit code was not recorded because post-run analysis was interrupted and resumed.

See `run-20261130-100k/benchmark-summary.json` and `corpus-integrity-after.json`.
