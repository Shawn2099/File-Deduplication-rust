# Phase 3 item 27 — concurrent scans and cache safety

## State

Harness built; not run. Execution stays gated until the full planned harness suite is built and the user authorizes it.

## Design

Generate 160 duplicate groups from deterministic bytes plus same-size/different-content negative controls. Start two independent Czkawka processes at a time: first with separate cache folders, then with a deliberately shared cache folder. Every process has a unique JSON/stdout/stderr location. Capture start/end times, process CPU, peak working set, exit code, cache inventory and result hashes.

Each JSON result is checked against an independent SHA-256 membership manifest. Record measured overlap duration; if the process intervals do not overlap, classify that pair as not achieving concurrent execution. All inputs and cache artifacts are under this generated experiment folder; no destructive options are passed.
