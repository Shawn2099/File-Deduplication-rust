# Experiment test-build matrix

**Rule for this work:** prepare the missing test plans and harnesses first. Do not execute the newly prepared tests until the suite is complete and the user asks to run it. Existing completed evidence remains preserved and is not silently rerun or replaced.

## Phase 1 — Initial engine experiments

| Plan items | Existing evidence | Build/run status |
|---|---|---|
| 1–10: basic detection, false positives, roots, large files, cache, exclusions, JSON, concurrency/interruption, permission/errors, scale | Reports and generated-only evidence exist under `experiments/01-*` through `10-*`; known limitations remain in `reports/EXPERIMENT_01_10_INDEX.md`. | Preserve. Do not rerun as part of the new suite unless a gap requires a focused follow-up. |

## Phase 2 — CLI flags and combinations

| Item | Existing evidence / remaining test need | Build status |
|---:|---|---|
| 11 | CLI inventory exists in `reports/CLI_FLAG_REFERENCE.md`; compare it against installed help and runtime evidence. | Audit only |
| 12 | BLAKE3/CRC32/XXH3 membership was compared in experiment 11. | Evidence exists; audit coverage |
| 13 | Hashing modes and prehash behavior; cache combinations and unchanged/modified-file correctness. | Harness built and audited at `experiments/phase2/13-hashing-modes-prehash/`; same-size mutation now preserves the original timestamp and group checks reject duplicate/inconsistent memberships. Not run |
| 14 | Minimum-size boundary semantics tested, including rejected zero. | Evidence exists; audit coverage |
| 15 | Cache persistence/correctness tested on small corpora; broader prehash combinations and threshold-boundary behavior remain. | Follow-up harness built and audited at `experiments/phase2/15-cache-persistence/`; not run. It does not infer cache membership from opaque file size alone. |
| 16 | Thread counts were compared, but small single-trial timing does not establish a winner. | Repeated benchmark harness built and audited at `experiments/phase2/16-thread-scaling/`; records per-process CPU/peak memory plus median/spread and complete SHA-256 membership. Not run |
| 17 | Directory/extension exclusions have generated-data evidence. | Evidence exists; audit coverage |
| 18 | Existing experiment 07 verifies compact/pretty/text schema; malformed/truncated validation, Unicode paths, console suppression and critical diagnostics need caller-level coverage. | Follow-up harness built at `experiments/phase2/18-output-integrity/`; not run |
| 19 | No systematic compatibility matrix for important flag combinations. | Harness built and audited at `experiments/phase2/19-flag-combinations/`; checks all combined output forms, exclusions, and `-N` stdout behavior against ground truth. Not run |
| 20 | Exit codes 0, 2 and 11 plus some false-success cases are documented; access-denied and later interruption classification remain. | Harness built and audited at `experiments/phase2/20-exit-codes/`; not run. Captures stdout/stderr diagnostics separately from exit codes and output validity. |

## Phase 3 -- Independent correctness verification

| Item | Remaining test design | Harness/evidence status |
|---:|---|---|
| 21 | Compare Czkawka results against independent SHA-256 ground truth. | Existing experiment 11 evidence audited: 7/7 non-empty groups matched, no false positives, and paths/sizes were validated. |
| 22 | Test same-size/different-content negative controls. | Existing experiment 01/11 evidence audited; item 13 adds same-size mutation with preserved timestamp. |
| 23 | Repeat unchanged files across fresh and cached scans; compare digest and membership. | Harness built at `experiments/phase3/23-hash-consistency/`; not run |
| 24 | Modify same-size content and add new generated duplicates under reused cache. | Covered by item 13 timestamp-preserved mutation/new-copy cases and item 15 cache matrix; not run |
| 25 | Assert complete duplicate-group membership and no false positives. | Included in SHA-256 membership assertions in built items 13, 15, 16, 18 and 19; not run |
| 26 | Validate JSON integrity, path existence, size and group consistency. | Existing experiment 07 schema evidence plus item 18 malformed/truncated, Unicode and output-path follow-up harness; not run |
| 27 | Concurrent scans with separate and shared cache paths; record output membership and cache integrity. | Harness built at `experiments/phase3/27-concurrent-cache/`; not run |
| 28 | Interrupt at early/middle/late scan stages; ensure no partial result is classified complete. | Harness built and audited at `experiments/phase3/28-interruption/`; records CPU/memory/time and partial JSON but classifies an interrupted process incomplete. Not run |
| 29 | Generated hard-link, symlink, junction and sparse-file cases, gated by permissions. | Harness built at `experiments/phase3/29-windows-file-edge-cases/`; not run; restricted link capabilities are recorded as skips. |
| 30 | Repeated-run determinism with explicit path canonicalization and output normalization. | Harness built at `experiments/phase3/30-repeatability/`; not run |
## Phase 4 -- Windows filesystem behavior

| Item | Remaining test design | Harness/evidence status |
|---:|---|---|
| 31 | Compare NTFS and exFAT using generated fixtures. | Harness built at `experiments/phase4/31-filesystem-format/`; not run. It reports NOT_AVAILABLE if either existing volume format is absent and never formats media. |
| 32 | Compare HDD and SSD performance with repeated timings. | Harness built at `experiments/phase4/32-hdd-ssd-performance/`; not run. It requires an unambiguous storage-device UniqueId match and records NOT_AVAILABLE instead of guessing. |
| 33 | Removable-drive disconnect/reconnect and drive-letter change on generated data. | Harness built at `experiments/phase4/33-removable-drive/`; not run. Requires a dedicated removable test volume and user-controlled disconnect/reconnect; the script never ejects or changes letters. |
| 34 | Workstation-authenticated SMB access, permissions/disconnect and large-share behavior. | Client positive-control harness built at `experiments/phase4/34-smb-client/`; not run. Existing positive control is Server 2016 self-UNC only. |
| 35 | Generated long-path fixture; test supported Windows/API and Czkawka behavior. | Harness built at `experiments/phase4/35-long-paths/`; not run. It does not alter OS long-path settings. |
| 36 | Standard-user vs administrator access with controlled generated ACL fixtures. | Harness built at `experiments/phase4/36-access-acl/`; prepared generated Users-readable and Administrators-only pairs with normal/elevated token comparison. Requires an elevated Prepare, then standard and elevated Scan runs. Not run. |
| 37 | Junction and symbolic-link traversal behavior. | Covered by item 29 generated link harness; existing privilege limits mean some cases may be skipped. Not run |
| 38 | Locked generated files; check completion, diagnostics and result correctness. | Harness built at `experiments/phase4/38-locked-files/`; not run. It locks only a generated pair and verifies hashes after releasing the handle. |
## Phase 5 — Performance optimization

| Item | Remaining test design |
|---:|---|
| 39 | 100k+ small files with independent SHA-256 ground truth and resource measurements. | Harness built at `experiments/phase5/39-100k-small-files/`; default is 100,000 × 4 KiB, 500 duplicate groups, complete pre-scan SHA-256 verification and single-run metrics. Not run. |
| 40 | Multi-gigabyte generated pairs with independent SHA-256 ground truth and resource measurements. | Harness built at `experiments/phase5/40-multigigabyte-files/`; default is one 2 GiB file pair (4 GiB total), gated by a free-space reserve and complete pre-scan SHA-256 checks. Not run. |
| 41 | Repeated thread/cache trials, randomized order, medians/dispersion, cache size and cold/warm controls. | Harness built at `experiments/phase5/41-cache-thread-matrix/`; 36 randomized measured scans plus 12 validated warm primes, inventory assertions and per-condition medians/ranges. Not run. |
| 42 | Additional cache-size and cold/warm controls. | Covered by the item 15 threshold/cache inventory cases and item 41 repeated cold/warm matrix. Both are built and remain unrun; no redundant harness added. |
| 43 | Controlled memory-pressure test on a non-production test host. | Safety-gated baseline/pressure harness built at `experiments/phase5/43-memory-pressure/`; bounded 128–2,048 MiB helper, 4 GiB available-RAM reserve, explicit non-production assertion and guaranteed helper release. Not run. |
| 44 | HDD/SATA SSD/NVMe repeated comparison with filesystem and OS cache conditions recorded. | Explicit-volume harness built at `experiments/phase5/44-hdd-sata-nvme/`; requires distinct confidently mapped PhysicalDisk UniqueIds, matching bus/media types and a dedicated-volume assertion; otherwise stops without scans. Not run. |

## Phase 6 — Product behavior

| Item | Remaining test design |
|---:|---|
| 45 | Hand-calculated recoverable-space cases for 2-, 3- and larger-copy groups; overflow handling. | Product-level plan drafted at `experiments/phase6/README.md`; awaits app/model implementation. |
| 46 | Metadata/timestamp precision, timezone and path-case behavior on generated files. | Product-level plan drafted at `experiments/phase6/README.md`; awaits app/model implementation. |
| 47–48 | History schema and rescan cases: unchanged, moved, renamed, modified and missing; never label missing as deleted. | Lifecycle/migration plan drafted at `experiments/phase6/README.md`; awaits app/history implementation. |
| 49 | CSV/JSON/PDF output completeness and escaping with Unicode, long paths and large groups. | Export/round-trip and rendered-PDF plan drafted at `experiments/phase6/README.md`; awaits app/export implementation. |
| 50 | Thousands-of-groups UI/data-model load and export behavior. | Large-result/UI performance plan drafted at `experiments/phase6/README.md`; awaits app/model implementation. |

## Phase 7 — Deployment

| Item | Remaining test design |
|---:|---|
| 51–56 | Deployment plans drafted at `experiments/phase7/README.md`: portable launch; install/upgrade; clean VM/dependencies and antivirus; uninstall/residual data; offline/network behavior; dependency/license/artifact review. All await an application build and disposable VM. |

## Supplemental safety cases

- `C:` user-data-only scope resolver: detailed test plan and contract vectors are in `experiments/phase6/README.md` and `experiments/phase6/safe-scope-vectors.json`; product-level integration tests await a Go scope resolver. Generated mock tree must verify protected roots never enter V1 default engine arguments, links do not escape allowed scope, and system paths are reported. Not run.
- Experiment 57, full `C:` scans on Windows 11 and Server 2016: the Windows 11 attempt ended `failed_or_incomplete`; JSON is valid but the engine exit code is unknown. The Server 2016 status is unresolved. Resume instructions and output locations are in `experiments/57-full-c-system-scan/PENDING.md`.
- Experiment 59, Rust Czkawka-core hash scan with JSON results and live JSONL progress: wrapper and independent generated-data validator are at `experiments/59-rust-core-json-progress/`. Uses hash mode with BLAKE3, disables caches, includes hard-link paths, and has no deletion path. The explicitly requested read-only full-C scan completed with warnings after 3,666.850 seconds; its result has 200,270 duplicate groups and 802 warnings. See `runs/full-c-20261130-024608/`.
- Experiment 60, FClones Rust core wrapper and separate basic UI: wrapper, UI, and notes are at `experiments/60-fclones-core-json-progress/`. The release wrapper and standalone eframe UI build successfully; the UI refreshes progress and read-only system/process metrics once per second, and Cancel stops the worker process. A generated fixture validated three duplicate groups against SHA-256, including empty files, and verified that the wrapper output directory was excluded. The read-only full-C scan completed with 206,495 groups and 668 warnings; see its run folder. Its JSON is complete according to the wrapper, but warnings mean full path coverage is not proven.
- Experiment 61, ad hoc Czkawka-vs-FClones resource comparison: user-authorized sequential runs on a generated 20,000 × 4 KiB corpus (100 exact duplicate groups), with 4 threads, BLAKE3, and engine caches disabled. All eight runs matched SHA-256 ground truth and the corpus remained unchanged. Three later warm repeats per engine had median elapsed time 2.908 s / process CPU 1.922 s / peak working set 23.2 MB for Czkawka, versus 3.909 s / 11.266 s / 19.8 MB for FClones. The first Czkawka pass was a 109.7 s outlier, so the benchmark is descriptive only and does not close Phase 5 items 39–40 or establish an overall engine winner. Artifacts: `experiments/61-engine-resource-benchmark/run-20261130-20k/`.
- Experiment 62, ad hoc 100K small-file comparison: both direct Rust wrappers matched all 500 SHA-256 groups; 100,000 input files remained unchanged. FClones ran first (105.472 s); Czkawka ran second (12.911 s). Since order/cache differs and the first FClones process exit code was not captured during orchestration recovery, treat this as descriptive only. It is not the gated Phase 5 item 39 harness run. Artifacts: `experiments/62-engine-choice-100k/run-20261130-100k/`.
- Experiment 63, ad hoc 4 GiB large-file pair comparison: both direct Rust wrappers returned exit code 0, matched the one SHA-256 group, reported no warnings/errors and left the pair unchanged. Czkawka took 3.038 s; FClones took 2.908 s. Pre-scan SHA verification likely warmed Windows' file cache, so this is not cold-storage throughput evidence and does not close the gated Phase 5 item 40. Artifacts: `experiments/63-engine-choice-4g/run-20261130-4g/`.
- Experiment 64, ad hoc correctness validation of supplemental corpora 13 and 14: both Rust wrappers matched all independent SHA-256 group memberships (15 groups/40 members for edge cases; 4 groups/25 members for the CA multinational corpus), with exit 0, no warnings, and unchanged inputs. This does not close any formal suite item. The CA-specific gaps are documented in `reports/CA_FIRM_VALIDATION_GAPS.md`; raw results and manifests are under `experiments/64-ca-corpus-correctness/run-20261130/`.
- Experiment 65, ad hoc CA multilingual/deep-path follow-up: a 16-file generated corpus covered Hindi, Tamil, Arabic and Chinese path names, 562-character paths, repeated document/temp files, empty files, and same-size negative controls. Both Rust wrappers matched all five SHA-256 groups/12 members, with exit 0, no warnings, and unchanged inputs. This does not close a formal suite item. Results are under `experiments/65-ca-multilingual-deep-paths/run-20261130/`.

## Build order

Phase 2–5 engine harnesses are prepared and syntax-parsed; none have been run. Phase 6 product-level cases and Phase 7 deployment procedures are drafted but cannot be executed until the application, UI, history, exports and installer exist. The next build task is the generated C:-scope resolver contract harness against the future Go resolver. Do not start application development yet. Do not run any newly prepared test until the test-build plan is complete and the user asks to execute the suite.
