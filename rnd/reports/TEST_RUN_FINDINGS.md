# Dedup test-run findings (compiled)

Compiled from the completed experiment runs and revalidations in this workspace. Evidence is for **Czkawka CLI 12.0.2** on the development Windows host, using generated test data only. No destructive operation was ever invoked.

## 1. Scope and evidence basis

- Primary engine: `engine/czkawka_cli.exe` version 12.0.2, binary SHA-256 `EB7C2009D2DD49CF5202ACBD65370CAECE0A3F819B9515E727CEDB1EC088ED1A`.
- All active scan inputs are generated datasets; no original user files were modified.
- Completed evidence covers experiments 01–11 (plus revalidation), supplemental corpus folder 12, experiment 34 (SMB), experiment 57 (full-C, incomplete), and experiment 58 (progress/ETA).
- Phase 2–5 follow-up harnesses are **built but not run**; Phase 6/7 cases await product implementation. Their status is in `reports/EXPERIMENT_TEST_BUILD_MATRIX.md`.

## 2. Core accuracy result

- `HASH` + `BLAKE3` with `-m 1` is the only verified configuration for exact duplicate discovery.
- Experiment 01: with `-m 1`, 4 expected groups / 9 files found; default minimum (`8192`) found only 1 group / 3 files.
- Experiment 02: `HASH` found the complete non-empty SHA-256 duplicate set with 0 false positives; `SIZE` produced 2 mixed-content groups; `NAME` and `SIZE_NAME` each produced 1 mixed-content group.
- Experiment 11: 7 non-empty SHA-256 duplicate groups (18 files) matched by exact path membership; BLAKE3, CRC32, and XXH3 agreed on membership; same-size/different-content control was not grouped.
- Supplemental 123-file corpus (exp 12): 10/10 non-empty SHA-256 duplicate groups matched (28 files), 0 false positives/misses; 2 same-size-different-content controls not grouped; 1 empty-file pair omitted at `-m 1` as expected.

## 3. Minimum file size

- Default minimum is 8192 bytes; `-m 1` is accepted; `-m 0` is rejected (exit 2).
- Thresholds are inclusive: an N-byte duplicate pair appears at `-m N` and disappears at `-m N+1` (verified for 1, 8, 8191, 8192, 8193).
- Empty-file duplicates are outside `dup`'s accepted range; detect zero-byte duplicates separately if required.

## 4. Search methods and hash types

- Verified hash types: `BLAKE3`, `CRC32`, `XXH3` (all accepted, exit 0 with `-W`, same membership).
- `SHA256` is rejected with parser error listing exactly BLAKE3/CRC32/XXH3 (exit 2, no JSON).
- `SIZE` is explicitly documented as inaccurate; `NAME`/`SIZE_NAME` unsuitable for final confirmation.
- BLAKE3 is the installed help's recommended hash and the selected default.

## 5. Multi-root scanning

- Repeated `-d` form verified for multiple roots.
- Experiment 03: clean scan of three generated roots found one 3-file group; all roots were on physical C:.
- No physical cross-volume conclusion (D: inaccessible for test data).

## 6. Large files and scale

- Experiment 04: generated 64 and 256 MiB pairs independently SHA-256 verified; each reported as one BLAKE3 group.
- Experiment 10: 5,000 files / 20.48 MB — all 100 expected groups / 200 files found across T=0/1/2/4; zero false positives.
- Supplemental corpus: 123 files / ~40.5 MB scanned in 0.176 s.

## 7. Cache behavior

- Cache enabled by default; `CZKAWKA_CACHE_PATH` selects persistent cache directory.
- `-H` disables cache (fresh scan); `-u` enables prehash cache (off by default).
- Experiment 05: five warm-cache and five disabled-cache results all matched 19 SHA-256 groups after a modification and new-file addition.
- Warm median 0.169 s vs disabled 0.150 s on 12.7 MB set — no statistically meaningful speedup at that size.
- Cache files observed: `cache_duplicates_Blake3_120.bin`, `cache_duplicates_Blake3_prehash_120.bin`.
- Recommendation: keep cache enabled by default for repeated scans; omit `-u` from default profile until larger repeated-scan benchmark shows gain; retain `-H` fresh-scan diagnostic mode.
- Concurrency (exp 08): three simultaneous scans with separate output/cache paths all exited 0 with identical parseable group membership.

## 8. Thread counts

- `-T 0` uses all available CPU threads; positive values limit scanning threads.
- Verified T=0/1/2/8 all accepted, exit 0, same membership.
- Experiment 10 single trials: T=0/1/2/4 took 2.030/2.033/2.251/2.033 s with same 100 groups — no statistically meaningful fastest setting.
- Recommendation: use `-T 0` for first production setting; let users cap threads later.

## 9. Traversal and exclusions

- Recursive by default; `-R` scans only top level.
- `-e` excludes absolute directories; `-E` wildcard items (e.g. `*/temp*`, `*.tmp`); macros `DEFAULT`, `$TRASH`.
- `-x` allowed extensions (macros IMAGE/TEXT/VIDEO/MUSIC); `-P` excluded extensions (bare token `tmp` verified).
- Experiment 06 verified recursive/non-recursive, `-e`, `-P tmp`, `-P .tmp`, wildcard `-E` after fixing a case-insensitive PowerShell harness bug.
- Bare and dot extension forms behave the same.

## 10. Output schema and integrity

- JSON top level keyed by file size (decimal string); each value array of duplicate groups; each group file objects with `path`, `modified_date` (Unix seconds), `size` (bytes), `hash` (64 lowercase hex BLAKE3; blank for non-hash modes).
- Experiment 07: compact (`-C`) and pretty (`-p`) parse to same data; compact is one line; modified_date matches filesystem `LastWriteTimeUtc` at whole-second precision; sizes match; hashes uniform within group.
- `-f` human text contains group sizes/paths, not full digest values.
- `-N` suppresses result listings but messages can still appear on stdout; `-M` suppresses messages/warnings/errors too.
- Scan-root prefix is lowercased in results; descendants retain case. Do not use raw path as durable file identity.
- Dedup must obtain creation time, extension, permissions, etc. from filesystem APIs (not in Czkawka output).

## 11. Exit codes

- 0: normal completed scan (no qualifying duplicates, or with duplicates when `-W`); **also observed on error paths**: missing scan root produced `{}` + critical message; missing output parent produced no JSON + error. Do not treat 0 alone as success.
- 2: invalid invocation/argument (unsupported hash, `-m 0`).
- 11: completed with duplicates when `-W` omitted; `-W` changes to 0.
- Other codes unclassified; later-stage interruption and I/O errors need separate classification.

## 12. Interruption behavior

- Experiment 11 interrupt probe: 49 files / 205,520,896 bytes, killed after 150 ms while running — no exit code, no JSON, no stdout/stderr. Early interruption can leave no output.
- Later-stage interruption not proven; any interrupted run remains untrusted.
- Full-C run (exp 57) emitted valid partial JSON but no confirmed exit code — treated as failed/incomplete.

## 13. Permission / error behavior

- Experiment 09: missing scan root and missing output parent both returned exit 0 but emitted critical errors; invalid output had no JSON.
- Deny ACL attempt did not actually deny reads; true access-denied traversal unverified.
- Hard-link creation returned Access denied; symlink creation required Administrator privilege; default and `-L` scans ran but without actual links.

## 14. Concurrency

- Three concurrent runs exited 0 with identical parseable results and separate caches (exp 08).
- Concurrency with shared cache paths not fully verified.

## 15. Full-C scan (experiment 57)

- Windows 11 production run: 4,985 s (1h22m55s), status `failed_or_incomplete`, engine exit code null, C: free ~1.997 GiB at end.
- Emitted 204,207,885-byte valid JSON: 161,185 duplicate groups / 662,926 file entries; 33,021 size buckets.
- Location memberships: Windows 7,105 groups/16,398 members; Program Files 33,244/173,558; ProgramData 10,496/11,312; Users 130,367/402,707; Other 42,223/58,951.
- 95 groups contain both `C:\Windows\` and `C:\Users\` paths.
- Treat as observed, potentially partial candidates — not a complete census. Raw JSON contains private user paths; retained, not shared.
- Cache inspected: `production-cache/cache_duplicates_Blake3_120.bin` (1,381,267 bytes) and `czkawka_cli.log` (7,141 bytes).
- Server 2016 status unknown (SSH denied).

## 16. SMB (experiment 34)

- Czkawka found a generated 2-file duplicate (1024 bytes each, matching SHA-256) through server's own UNC path `\\SERVER\Share\...` on Server 2016; exit 0; one group.
- Only proves server-side traversal of its own share. Workstation-to-share authentication/access unverified; permission errors, disconnects, latency, large-share behavior unverified.

## 17. Progress / ETA (experiment 58)

- Python native-mode run completed against generated data: 3,996.1 s on C:, exit 0, valid JSON (204,684,897 bytes).
- Progress stream status `not_applicable` (installed CLI lacks `--json-progress`); no live progress events captured.
- JSONL protocol mock validated adapter but did not run Czkawka.
- Live JSONL engine validation pending (isolated Rust patch not built).

## 18. Recommended production command

```text
czkawka_cli.exe dup -d <absolute-root-1> -d <absolute-root-2> -m 1 -s HASH -t BLAKE3 -T 0 -p <unique-result.json> -N -W
```

- Set child-process `CZKAWKA_CACHE_PATH` to stable writable Dedup-owned cache dir; do not pass `-H` for routine scans; do not add `-u` to default profile.
- Capture stdout, stderr, exit code, engine version, arguments, timestamps.
- Require all input roots exist before launch; create output parent in advance; require process completion + parseable non-stale JSON.
- Validate each path exists and is under approved scan root; compare `size`/`modified_date` with filesystem; require ≥2 distinct paths per group; no repeated paths; recompute SHA-256 before any irreversible action.
- Keep scan/report read-only: omit `-D`, `-Q`, `-y`; no hard-link creation.
- Write each run to a new unique path; ignore unless recognized completed state.

## 18b. Errors and failures observed during test runs

- **False-success exit codes:** missing scan root returned exit 0 with `{}` JSON plus a critical diagnostic; missing output parent returned exit 0 with no JSON plus an error. Exit code alone is unreliable.
- **Interrupted scans:** early kill (150 ms) produced no exit code and no JSON; full-C run emitted valid but unverified partial JSON with no confirmed exit code. Any interrupted run is untrusted.
- **Full-C scan (exp 57):** Windows 11 run ended `failed_or_incomplete` after 4,985 s; C: free space fell to ~1.997 GiB; last stdout lines contained access-denied and sharing-violation warnings. Earlier Task Scheduler attempt produced no stdout/stderr/JSON/exit code.
- **Server 2016 access:** SSH denied; completion state unknown; duplicate remote scan not started.
- **Permission/ACL test did not actually deny reads:** the deny ACL failed to block traversal, so true access-denied behavior remains unverified.
- **Link creation blocked:** hard-link creation returned Access denied; symlink creation required Administrator privilege. Default and `-L` scans ran but without real links.
- **Unavailable test media:** D: drive inaccessible for generated data; all multi-root tests ran on physical C: only.
- **Harness bugs corrected:** experiment 06 first pass had a malformed `-P` invocation / case-insensitive PowerShell bug; revalidation summary first pass had malformed multiple-root and uppercase `-P` helper invocations. Corrected results are in `revalidation3/`.
- **Legacy data loss:** the original experiment 04 script deleted its larger generated corpus; only 640 MiB total is revalidated.
- **Cache performance:** no speedup observed at small corpus size (warm 0.169 s vs disabled 0.150 s).
- **Thread performance:** single-trial differences (2.030/2.033/2.251/2.033 s) are not statistically meaningful; no reliable winner.
- **Progress reporting:** installed CLI lacks `--json-progress`; no live progress events captured (status `not_applicable`).
- **Unverified completion claims:** experiments 31–56 are claimed complete but no matching reports were found. Supplemental folders 13–14 have since been ad hoc validated against independent SHA-256 ground truth for both Rust wrappers; see `experiments/64-ca-corpus-correctness/run-20261130/`. A multilingual, CA-shaped deep-path follow-up passed in experiment 65. Valid office-format and access-restriction gaps remain in `reports/CA_FIRM_VALIDATION_GAPS.md`.
- **Invalid invocation:** unsupported hash `SHA256` and `-m 0` correctly rejected with exit 2.

## 19. Unverified / limitations (do not overclaim)

- Physical cross-volume scanning; true access-denied traversal; hard/sym links/junctions; sparse files; locked files; long Windows paths; NTFS vs exFAT; HDD vs SSD; removable drive disconnect/reconnect; changed drive letters.
- SMB client workstation auth/access; permission errors; disconnects; latency; large-share.
- Later-stage interrupted JSON partial output; cache correctness under same-size modifications; stable repeated timing on representative datasets.
- Prehash (`-u`) behavior; combined-flag compatibility systematically; output integrity Unicode/long paths; exit-code classification exhaustive.
- Product behavior: recoverable-space math; timestamps/timezone/path-case; history/rescan semantics; CSV/JSON/PDF completeness at large counts; UI performance.
- Deployment: install/upgrade/uninstall; clean VM; AV compatibility; offline; licensing.

## 20. Not-yet-run harnesses

- Phase 2–5 engine harnesses (items 13–44) are prepared and syntax-parsed but **not run**.
- Phase 6 product cases and Phase 7 deployment procedures drafted, await app implementation.
- Generated C:-scope resolver contract vectors exist but no Go resolver yet.
- Experiment 59 (Rust core JSON progress) prepared but not built (insufficient C: free space).

---

See also: `reports/ENGINE_RECOMMENDATIONS.md`, `reports/CORRECTNESS_VERIFICATION.md`, `reports/CLI_FLAG_REFERENCE.md`, `reports/FLAG_COMPATIBILITY_MATRIX.md`, `reports/EXIT_CODE_REFERENCE.md`, `reports/CZKAWKA_RESULT_SCHEMA.md`, `reports/EXPERIMENT_01_10_INDEX.md`, `reports/EXPERIMENT_TEST_BUILD_MATRIX.md`, `reports/RESEARCH_STATUS_2026-11-29.md`.
