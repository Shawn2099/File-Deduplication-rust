# Phase 3 item 30 — repeated-run determinism

## State

Harness built; not run. It is gated until the complete test-build matrix is ready and the user authorizes execution.

## Design

Generate several exact duplicate groups plus equal-size/different-content controls. Run the unchanged fixture multiple times with cache disabled and with a reused cache. Canonicalize each result by lowercased full path, size, Unix modified timestamp, and BLAKE3 digest; sort group members and groups, then compare the complete canonical representation and independent SHA-256 membership across runs.

Store raw JSON, stdout/stderr, exact argument arrays, exit status, elapsed time, raw JSON SHA-256, canonical JSON and canonical hash per run. This distinguishes stable logical results from incidental JSON formatting or property ordering. No original files or destructive options are involved.
