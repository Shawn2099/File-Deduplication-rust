# Phase 4 item 31 — NTFS versus exFAT

## State

Harness built; not run. It is gated until the full test-build suite is complete and the user authorizes execution.

## Safety and design

The harness inspects ready volumes and never formats, mounts, ejects or changes filesystem settings. It selects an existing NTFS volume and an existing exFAT volume, then creates a small, uniquely named generated fixture directory on each. Only those generated directories are scan roots. Both fixtures contain identical duplicate and same-size/different-content controls, verified independently with SHA-256.

If no ready exFAT or NTFS volume is available, the run records `NOT_AVAILABLE` and the missing filesystem; it does not claim a cross-filesystem result. It records volume format, total/free bytes, engine version/hash, output, exit code, duration and exact membership. Generated data is retained for audit and is never deleted automatically.
