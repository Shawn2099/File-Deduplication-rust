# Dedup research status — 2026-11-29

## Workspace reviewed

- Product and scope: [`Dedup_Product_and_Engineering_Plan.md`](../Dedup_Product_and_Engineering_Plan.md).
- Existing engine references: CLI flag reference, result schema, exit-code reference, compatibility matrix, engine recommendations, and correctness verification under `reports/`.
- Experiment evidence: generated-data reports and revalidations for experiments 01–11. The reports retain caveats about same-volume-only scans, permissions, links, cache behavior, performance sample sizes, and interrupted scans.
- Supplemental generated corpus folders 12–14 exist. Folder 12 now has a completed SHA-256 comparison run; folders 13–14 contain generators/data but no result reports yet. Their folder numbers do not align one-to-one with the engineering plan's Phase 2 numbering.
- The supplied status says experiments 31–56 are complete. Apart from the new partial SMB record for experiment 34, no matching experiment reports for those cases were found in the reviewed workspace. Treat the other completion claims as unverified until their evidence is located.
- Root [`AGENTS.md`](../AGENTS.md) now contains the persistent project scope, technologies, experiment caveats, and engineering rules.

## New results

- Supplemental 123-file corpus: Czkawka matched all 10 non-empty independent SHA-256 duplicate groups (28 files), with zero false positives/misses; same-size-different-content controls were not grouped. The empty group was omitted at `-m 1`, as expected. Evidence: `experiments/12-real-world-like-corpus/run-20261129/`.
- Server 2016 SMB: Czkawka found a generated two-file duplicate through the server's own published SMB UNC path. The generated fixture and exact one-byte engine cache file were removed. Evidence: `experiments/34-smb-share-scanning/`.
- Workstation-to-share SMB authentication/access remains unverified. The local workstation Czkawka process reported the UNC root as missing; SSH access does not grant SMB access.

## Harness preparation progress

- Phase 2–5 engine follow-up harnesses have been prepared and PowerShell syntax-parsed. They have not been run, per the current instruction to finish the suite before executing it. See [`EXPERIMENT_TEST_BUILD_MATRIX.md`](EXPERIMENT_TEST_BUILD_MATRIX.md) for item-level status.
- Phase 6 product behavior plans now cover recoverable-space math, timestamps/paths, history/rescans, exports, and large result sets. Phase 7 plans cover packaging/deployment. They cannot be executed until corresponding product components exist.
- The user-data-only `C:` scope contract includes generated path vectors in `experiments/phase6/safe-scope-vectors.json`; no resolver implementation exists yet, so these vectors have not been tested against Dedup.

## Important missing or incomplete evidence before development

1. **Engine behavior:** dedicated hashing-mode/prehash behavior (`-u` and related cache options); systematic combined-flag compatibility; later-stage interruption and partial-JSON handling; cache correctness under same-size modifications; stable repeated timing on representative datasets.
2. **Correctness and filesystems:** true denied-access traversal; hard links, symlinks and junctions; sparse files; locked files; long Windows paths; NTFS vs exFAT; physical cross-volume comparison; changed drive letters and disconnect/reconnect behavior.
3. **C: safety boundary:** the plan now requires a generated-tree test proving that a `C:` selection resolves only to approved user-data folders and never passes protected Windows/system paths to Czkawka. This new supplemental case has not been run.
4. **Network shares:** client workstation authentication and scanning over SMB, plus permission errors, disconnects, latency and large-share behavior. Experiment 34 only proves server-side traversal of its own share with a tiny generated positive control.
5. **Product behavior:** recoverable-space math, Windows metadata/timestamp behavior, history semantics for moved/renamed/missing files, and CSV/JSON/PDF completeness at large result counts.
6. **Release readiness:** clean Windows 10/11 installation, portable mode, installer/uninstaller, offline operation, antivirus compatibility, and exact dependency/license redistribution obligations.
7. **Evidence audit:** locate the claimed completed experiments 31–56 and assess their artifacts before using those completion claims as a development gate.

## Recommended next build task and experiment

Finish the generated-only user-data scope-resolver harness and wire its acceptance vectors into the eventual Go resolver tests. Then, when the harness build is complete and execution is authorized, run Phase 2 item 13 (**hashing modes and prehash behavior**) against generated data. It verifies the relevant options against installed Czkawka 12.0.2, compares prehash enabled/disabled results against SHA-256 ground truth, and includes a same-size content mutation with unchanged timestamp and fresh/reused cache cases. The harness is prepared; no new result exists yet.

Do not begin application development until the remaining correctness, filesystem, product, deployment, and licensing evidence is reviewed and explicit acceptance criteria are met. Absolute certainty is not attainable; controlled tests can establish bounded confidence for the supported configurations.
