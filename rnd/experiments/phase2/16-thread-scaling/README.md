# Phase 2 item 16 — thread scaling

## State

Harness built and audited; **not run**. It waits for completion of the full test-build suite and user authorization.

## Design

Generate a 5,000-file, 20 MiB corpus with 100 exact duplicate pairs and unique negative controls. Independently hash every generated file with SHA-256. Run five interleaved rounds at verified thread settings `1`, `2`, `4`, and `0`, with Czkawka cache disabled. Each run must match the complete ground-truth groups before its timing is retained.

The rotated schedule reduces ordering bias; report per-run elapsed time, process CPU time, peak working set, median and spread by thread count. This remains a single-host benchmark with uncontrolled OS file-cache state, not a universal performance claim. Every result is checked for unique paths/groups, valid BLAKE3 hashes, sizes, and exact SHA-256 membership. The script records CPU count, CLI version/hash, commands, stdout/stderr, exit codes and JSON outputs. It never scans files outside its generated fixture and uses no destructive options.

## Run gate

Do not execute until the test-build matrix is complete and the user authorizes running the suite. `-RunAfterSuiteBuild` is required.
