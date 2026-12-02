# Experiment 63 — 4 GiB large-file engine comparison

Ad hoc, user-authorized direct runs of the existing Rust wrappers, outside the pending PowerShell suite harness. The generated corpus contains one exact duplicate pair of 2 GiB files (4 GiB total). BLAKE3, four threads and disabled engine caches were used. Czkawka ran first; FClones ran second. Each result directory contains JSON results, progress, resource samples and a summary.

Both engines returned exit code 0, found the one expected group, reported no warnings or errors, and confirmed the generated corpus still matched its SHA-256 manifest. Czkawka took 3.038 seconds (1.891 CPU seconds, 10.7 MB peak working set, 4.272 GB process I/O reads). FClones took 2.908 seconds (2.297 CPU seconds, 11.6 MB peak working set, 4.295 GB process I/O reads).

The generator and runner SHA-256-verified the corpus immediately before each scan, so the 4 GiB payload was likely in Windows' file cache. Treat these as cache-resident timings; process I/O byte counts do not prove physical disk throughput. This is not a cold-storage benchmark and does not establish an overall engine winner.

The retained corpus manifest and both run folders are under `run-20261130-4g/`.
