# Phase 6 — Product behavior test plans

**State:** plans drafted; no Dedup application exists to execute them yet. Each case must use isolated generated fixtures. Any missing app-level evidence remains pending until an implementation is available; an engine CLI pass does not satisfy a GUI, history, or export test.

## 45 — Recoverable-space arithmetic

**Fixture:** generated groups with 2, 3, and 10 identical files; additional groups of unequal sizes; one-byte, zero-byte and boundary-size cases; synthetic values near the chosen integer limit.

**Assertions:** recoverable bytes equal `size × (members − 1)` per group; total equals the sum of groups; singleton files contribute zero; a group with `n` copies retains exactly one copy in the arithmetic model; overflow is detected and reported without wraparound. The UI must label this as a potential estimate and must not initiate deletion.

**Evidence:** input manifest, expected hand calculation, rendered totals, machine-readable model output, test logs. Test the pure calculation separately from UI formatting.

## 46 — Metadata, timestamps and paths

**Fixture:** generated files with identical content but different names/extensions, controlled UTC timestamps including sub-second values, timezone changes, mixed-case paths on case-sensitive and case-insensitive filesystems when available, Unicode names, and long paths.

**Assertions:** exact-content membership remains independent of name, extension, timestamp and path case; displayed metadata matches the OS APIs and explicitly states timestamp precision; sorting/filtering do not mutate membership; timezone display converts the same UTC instant correctly; unsupported filesystem cases are recorded as unavailable instead of inferred.

**Evidence:** filesystem type, raw UTC metadata, local display settings, expected and actual rows, exported round-trip comparison.

## 47–48 — Scan history and rescan lifecycle

**Fixture and sequence:** scan a generated tree; rescan unchanged; move a file; rename a file; change file content while retaining size; then make one path unavailable without deleting its contents. Capture a history snapshot after each operation.

**Assertions:** new scans get unique IDs and timestamps; unchanged scans remain distinguishable; moves/renames are represented as changed paths, not duplicate old records; modified content receives a new identity; missing/unavailable means `not observed` or `unavailable`, never `deleted`; history is local, versioned, parseable, and survives app restart; corrupt/older schema handling preserves recoverable records.

**Evidence:** before/after generated manifests, history JSON, migration logs, restart checks and user-facing labels. Never delete or mutate original user files to simulate a lifecycle step.

## 49 — CSV, JSON and PDF export

**Fixture:** Unicode paths, quotes/commas/newlines in names where the filesystem permits them, long paths, empty results, one group, thousands of groups, large sizes, timestamps, and potentially recoverable totals.

**Assertions:** CSV quoting and UTF-8 round-trip; JSON schema, escaping, stable field types and valid parse; PDF page count, readable columns, repeated headers, no clipped paths/totals, and accurate summary values. All formats represent the same selected result set and include an export timestamp/schema version. Export is read-only and contains no unintended files outside the chosen output.

**Evidence:** fixture ground truth, exported files and hashes, parser round-trip reports, rendered PDF page images, UI selections and logs.

## 50 — Large result set and UI/data model

**Fixture:** generated result sets at 1k, 10k and 50k groups, with varied group sizes, long/Unicode paths, and large totals. Use a deterministic model fixture first; then a separate engine-produced fixture.

**Assertions:** complete membership and totals at every size; sort/filter correctness; scrolling and selection do not omit rows; memory remains within a documented budget; UI stays responsive during load/export; cancellation yields a clearly incomplete state; export matches the selected result set. Record cold and warm loads separately.

**Evidence:** generated dataset hashes, UI timings, process CPU/memory samples, screenshot/video where needed, export hashes and independent membership validation.

## Supplemental — Safe `C:` user-data scope and Windows-system classification

The default V1 scope resolver must scan only selected user-data locations and must reject protected/system roots such as Windows, Program Files, ProgramData, boot/recovery areas and application-owned state. Generated mock-path vectors are recorded in `safe-scope-vectors.json`; these are acceptance data only, not a test run. A generated mock `C:` tree must prove that default engine arguments contain only allowed user paths, including when a selected folder is nested below a protected path. Symlinks/junctions must not escape the allowed root. The UI must show skipped protected paths and why they were skipped.

Keep the full-volume experiment separate from the default feature behavior. Experiment 57 is an explicit, read-only research scan for duplicated Windows/system files; review only the system-path classification artifact. Finding a system-file duplicate is research evidence and must never enable deletion. There is no delete, move or quarantine action in V1. Any future destructive feature requires a separate product decision and hazard review.

**Evidence:** generated tree manifest, resolved roots, final CLI arguments, skipped-path report, link traversal tests, system/user classification list, and the full-C read-only experiment result when complete. Do not use actual Windows files as the test corpus for the scope-resolver unit tests.
