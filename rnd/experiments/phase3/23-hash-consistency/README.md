# Phase 3 item 23 — hash and membership consistency

## State

Harness built; not run. It remains behind the suite-build gate.

## Design

Create one three-file exact duplicate group and one equal-size/different-content pair in a new generated fixture. Compare three cache-disabled scans and two persistent-cache scans from separate processes. Independently calculate SHA-256, then compare exact paths, reported BLAKE3 values, sizes and group membership across every run. Record per-run JSON bytes/hash, stdout/stderr, exit code and elapsed time.

This checks repeatable engine hash values and result membership on unchanged files. It does not make a cryptographic collision-resistance claim. The script verifies the installed help and uses no destructive option.
