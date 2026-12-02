# Phase 4 item 32 — HDD versus SSD performance

## State

Harness built; not run. It is gated until the full test-build suite is complete and the user authorizes the run.

## Safety and design

The harness maps only ready volumes to physical-media metadata using Windows Storage cmdlets. It will not guess from drive letters or names. If a reliable HDD and SSD pair cannot be identified, it records `NOT_AVAILABLE` without benchmarking or changing hardware settings.

On both media types it creates the same small generated duplicate corpus in a unique folder, verifies it with SHA-256, and scans only that folder. Three alternating rounds use cache-disabled HASH/BLAKE3 scans. It records elapsed and process CPU time, peak working set, filesystem/device metadata, exact commands, stdout/stderr, exit status, output hashes, and median/spread. OS file-cache state remains uncontrolled and is documented; no universal speed claim is made.
