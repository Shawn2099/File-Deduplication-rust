# Dedup project context

## Product

Dedup is a simple, read-only Windows desktop application that finds exact duplicate files across multiple drives and folders.

## Planned technology

- Go for application logic.
- Fyne for desktop GUI.
- Czkawka CLI for duplicate detection.
- BLAKE3 hashing.
- TOML configuration.
- JSON results and local scan history.
- `slog` for logging.
- Inno Setup for Windows installation.

## Core features

- Scan all drives, selected drives or custom folders together.
- Default a `C:` scan to user data folders; exclude Windows, application and protected system paths from engine roots and results.
- Group exact duplicate files across locations.
- Show file paths, names, sizes, extensions and timestamps.
- Calculate potentially recoverable storage.
- Filter and sort results.
- Reveal files in Windows Explorer.
- Maintain scan history and logs.
- Export CSV, JSON and PDF.
- Never automatically delete or modify files.

## Out of scope for V1

- Cloud services and accounts.
- Web dashboard and REST API.
- PostgreSQL and Redis.
- AI or similarity detection.
- Automatic deletion, movement or quarantine.
- Advanced scheduling.

## Experiment status

Experiments 1–10: Completed (workspace includes revalidation notes and evidence; inspect before relying on any claim).

Experiments 11–20: Pending overall. Experiment 11 has a substantial CLI/hash validation run and evidence, but its coverage does not close every Phase 2 item; review evidence and gaps before changing status.

- CLI flag inventory.
- Hash algorithm comparison.
- Hashing modes.
- Minimum file-size thresholds.
- Cache combinations.
- Thread benchmarking.
- Exclusion behaviour.
- Output formats.
- Combined flag compatibility.
- Exit-code verification.

Supplemental generated corpus folders 12–14 exist. The 2026-11-29 run in `experiments/12-real-world-like-corpus/run-20261129/` matched all 10 non-empty SHA-256 duplicate groups in that synthetic corpus. These folder numbers do not map one-to-one to the engineering plan's Phase 2 experiment numbers; do not mark Phase 2 complete based on folder names alone. Folders 13–14 currently have generated data but no validation report.

Experiments 21–30: Pending overall.

- Independent SHA-256 ground-truth comparison.
- Same-size different-content verification.
- Hash consistency.
- Cache correctness.
- Duplicate group completeness.
- JSON integrity.
- Concurrent execution.
- Interrupted scans.
- Filesystem edge cases.
- Repeatability.

Experiments 31–56: Completed (workspace has not yet been fully audited against these claims; inspect evidence before relying on them).

## Current objective

Build or complete the remaining experiment plans and harnesses one case at a time. Do not execute the newly built suite tests until the planned suite is complete. Do not start application development yet. The Windows 11 full-`C:` read-only scan has ended as `failed_or_incomplete`; its JSON is valid but its engine exit code is unknown. The Server 2016 full-C scan status remains unknown because SSH access was denied. Use `experiments/57-full-c-system-scan/PENDING.md` to resume.

The experiment inventory and harness-build progress are tracked in `reports/EXPERIMENT_TEST_BUILD_MATRIX.md`. New PowerShell experiment harnesses require `-RunAfterSuiteBuild` and must not be invoked until the suite is complete and the user authorizes execution.

## Engineering rules

1. Never guess Czkawka CLI flags.
2. Verify options against the installed executable.
3. Never modify or delete original user files.
4. Use generated test datasets.
5. Record commands, outputs, metrics and errors.
6. Never invent experimental results.
7. Preserve all existing experiment results.
8. Recommend changes based on evidence.
9. Keep the architecture simple and production-reliable.

## Evidence and platform notes

- The current validated engine is Czkawka CLI 12.0.2; evidence is primarily from generated datasets on the development Windows host.
- The root `Dedup_Product_and_Engineering_Plan.md` is the source engineering plan. Reports in `reports/` and run artifacts under `experiments/` document the evidence and remaining gaps.
- Physical multi-volume behavior, true access-denied traversal, hard links, symbolic links, and late-stage interruption behavior remain documented limitations.
- A positive SMB UNC control is recorded in `experiments/34-smb-share-scanning/`; it ran on Server 2016 through that host's own share. Separate workstation-to-share authentication/access remains unverified.
- The engineering plan includes a generated-tree test for the `C:` user-data-only boundary and an explicitly authorized, read-only full-`C:\` exploratory scan on Windows 11 and Server 2016. Keep the exploratory scan separate from the V1 user-data-only default; never delete or modify scanned files. The Windows 11 run at `experiments/57-full-c-system-scan/win11/production-run-20261129-223243/` ended `failed_or_incomplete`; its valid JSON includes observed Windows-path duplicate candidates but is not a complete census. See `experiments/57-full-c-system-scan/PENDING.md` and `analysis-summary.json`. The Server 2016 status remains unresolved pending host access.
- Keep all validation read-only against user/server data. Only use a designated generated test folder for any write/delete lifecycle probe, and retain its evidence.
- Progress/ETA work is tracked under `experiments/58-progress-and-eta/`. The Python native-mode run passed against generated data; a JSONL protocol mock validated the adapter but did not run Czkawka. Live JSONL engine validation remains pending because the installed CLI lacks `--json-progress` and the isolated Rust patch has not been built.
