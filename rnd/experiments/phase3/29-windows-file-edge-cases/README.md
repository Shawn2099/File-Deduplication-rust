# Phase 3 item 29 — hard links, symbolic links, junctions and sparse files

## State

Harness built; not run. It is gated until the remaining suite harnesses are complete and the user authorizes execution.

## Safety and design

All targets and link objects are created under a fresh generated fixture. The script never follows a link to a path outside that fixture, creates no link loops, and performs no delete/move operation. Link creation is attempted with the Windows `mklink` forms verified from local help; failures such as missing symbolic-link privilege are recorded as skipped capabilities rather than invented results. Sparse files use the locally verified `fsutil sparse setFlag` and `setRange` forms, with content hashes checked before scanning.

The baseline exact duplicate control and sparse pair have explicit expected memberships. Hard-link behavior is compared with default filtering and `-L`; file symlink, directory symlink and junction traversal are recorded as observations because filesystem/engine policies can legitimately differ. The JSON, member paths, sizes, hashes, exit codes, diagnostics and link-creation outputs are retained per scan.
