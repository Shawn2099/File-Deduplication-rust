# Phase 4 item 36 — Standard and elevated ACL access

## State

Harness prepared; not run. It needs two scan runs against the same generated fixture: once from a normal PowerShell token and once from an elevated token.

## Safety and setup

`Prepare` requires elevation and refuses to reuse an existing `C:\ProgramData\Dedup-Experiment36` path. It creates two identical 128 KiB duplicate pairs under a unique run folder: one readable by `BUILTIN\Users`, and one readable only by `BUILTIN\Administrators` plus SYSTEM. It does not touch existing files. It never deletes the generated fixture; remove it manually only after evidence review.

The runner checks the installed Czkawka help before scanning. It scans only the generated fixture tree, stores each run's output under that Windows account's `%TEMP%`, captures exact arguments, stdout, stderr, exit code, duration and JSON SHA-256, and checks group membership against generated-file SHA-256 ground truth. It records the current token identity and whether the current process is elevated.

## Procedure (after the full harness suite is built)

1. Open PowerShell as Administrator and run `Run-Experiment36.ps1 -Mode Prepare -RunAfterSuiteBuild`. Record the printed RunId.
2. Open a normal, non-elevated PowerShell window and run `Run-Experiment36.ps1 -Mode Scan -RunId <RunId> -RunAfterSuiteBuild`.
3. Open an elevated PowerShell window and repeat the same Scan command.
4. Collect both `%TEMP%\Dedup-Experiment36-<RunId>-...` evidence directories.

Expected result: the standard token cannot independently read the Administrators-only file and finds exactly the Users-readable pair; the elevated token can read it and finds both pairs. Each run records that independent ACL read check, executable diagnostics, exit code and membership. A nonzero exit, missing JSON, identity mismatch, incorrect ACL read result, or missing expected membership is incomplete or a mismatch, never a pass. This tests Windows ACL behavior for the scanner CLI; it does not establish application-level filtering of Windows system paths.

If local policy changes built-in Users/Administrators ACL behavior, preserve the output as observed and report the policy. Do not broaden ACLs or change system policy to force a pass.
