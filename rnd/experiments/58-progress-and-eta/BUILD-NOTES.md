# JSON progress engine build

## Source and patch

- Upstream release: Czkawka 12.0.2
- Release commit: `f9be31f586f9473a91b9fe3785b7ba76ddaecf44`
- Source checkout: `czkawka-12.0.2/`
- Reproducible source diff: `czkawka-12.0.2-json-progress.patch`
- New CLI option: `--json-progress` (global; accepted after `dup`)
- Event channel: one JSON object per progress update on stderr, carrying `stage`, `label`, `is_indeterminate`, entry and byte counters, stage percentage, and overall percentage.

The original `engine/czkawka_cli.exe` has not been changed. Build output must be written to this experiment's `build/` directory and must not overwrite the installed engine.

## Required build toolchain

The upstream `czkawka_cli` manifest declares Rust `rust-version = "1.94.1"` and edition 2024. Rust 1.94.1 MSVC is installed for the current Windows user, and `%USERPROFILE%\.cargo\bin` is on the user PATH. The MSVC linker and Windows SDK are still absent, and Cargo has no dependency registry. The latest measured C: free space is about 7.61 GiB. Do not start the Czkawka build until a supported linker is available.

After the scan completes and the required toolchain is available, build the isolated binary with:

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot 'build'
cargo build --manifest-path (Join-Path $PSScriptRoot 'czkawka-12.0.2\Cargo.toml') --locked --release -p czkawka_cli
```

Run the command only after a supported linker is installed and there is several GiB of free space. The resulting `build\release\czkawka_cli.exe` should be copied to `build\czkawka_cli-json-progress.exe`, then its `dup --help` must be checked for `--json-progress`. Use that binary with `Run-Czkawka-Monitored.py run --mode jsonl --progress-option=--json-progress ...` only after generated-data integration verifies event parsing, progress monotonicity, ETA behavior, result correctness, and read-only operation.

## Current state

Official source was fetched at commit `f9be31f586f9473a91b9fe3785b7ba76ddaecf44`. The patch adds the global `--json-progress` flag, routes the existing progress channel to a JSONL stderr writer, and declares the existing `serde_json` dependency. `ProgressData` remains in the Rust core; the CLI serializes a stable explicit event schema without changing the core structs.

The patch has not been compiled or run. The Python JSONL consumer is wired to the event field names emitted by the patch. On 2026-11-30, Rust 1.94.1 was installed from the official rustup source for the current Windows user, and `%USERPROFILE%\.cargo\bin` was added to the user PATH. The executable still cannot be linked because this host has no MSVC linker or Windows SDK.

The full-C scan stopped as `failed_or_incomplete`; its result JSON is syntactically valid but the engine exit code is unknown. The native-mode generated-data runner completed successfully. A mock JSONL protocol run also exercised the Python subprocess/telemetry path, but did not run Czkawka. C: had about 7.61 GiB free on 2026-11-30. The patched Czkawka binary and a real JSONL engine integration run remain pending until a supported linker and adequate build space are available.

## 2026-11-29 follow-up

- The Python runner's `--help` command ran successfully.
- Rust 1.94.1 was confirmed installed under the task-specific temporary `RUSTUP_HOME` and `CARGO_HOME`; no global Rust installation was used.
- Zig 0.15.2 was downloaded to the same temporary toolchain folder. Its extraction did not produce `zig.exe`; the extraction attempt was stopped to avoid further disk use while the full-C scan is near its reserve.
- Experiment 57 finalized `failed_or_incomplete` at `2026-11-29T18:25:49Z` (UTC), elapsed 4,985 s; engine PID 25392; exit code null; output JSON 204,207,885 bytes. The JSON parses, but full-scan completion cannot be confirmed. See `experiments/57-full-c-system-scan/win11/production-run-20261129-223243/analysis-summary.json` for a path-redacted aggregate analysis. The emitted groups include Windows-directory duplicate candidates.
- C: free space measured about 1.988 GiB after creating the 12,288,000-byte fixture and native-mode run output. No real Czkawka JSON-progress build or engine ETA run was completed. The full-C run is no longer active, so later generated-only checks do not alter its scan inputs.

## 2026-11-30 online review and ETA hardening

Online sources reviewed:

- Czkawka core emits stage, entry, and byte counters and marks indeterminate stages explicitly: [core instruction](https://github.com/qarmin/czkawka/blob/f9be31f586f9473a91b9fe3785b7ba76ddaecf44/instructions/Instruction_Core.md).
- `indicatif` exposes ETA/rate/reset APIs and decays its estimate during stalls: [ProgressBar API](https://docs.rs/indicatif/latest/indicatif/struct.ProgressBar.html), [estimator source](https://docs.rs/indicatif/latest/src/indicatif/state.rs.html).
- Microsoft says not to show a percentage/ETA for indeterminate work, not to show 100% before completion, refresh ETA at least every five seconds, and avoid false precision: [Windows progress-bar guidance](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars).

The Python adapter now validates the patched top-level event schema, uses Czkawka's own displayed percentages, suppresses ETA during indeterminate work, resets the rate on stage/denominator/counter changes, uses a five-second EWMA warmup, counts down between samples, and hides ETA after 30 seconds without counter movement. It keeps stage progress at 99% maximum until the engine exits successfully. Status sampling and the watcher default to five seconds; valid JSONL events are recorded individually, with event counts and invalid-event warnings.

Validation after hardening: Python CLI help passed. Synthetic event checks passed for the five-second warmup, 40-to-35-second ETA countdown, stall suppression, indeterminate suppression, denominator reset, monotonic percentage clamp, pre-exit 99% cap, and strict schema rejection. These are Python-side checks only. The stock installed engine was verified to reject `--json-progress` before creating a run directory. A protocol-mock JSONL run exercised the Python subprocess path; no real Czkawka JSONL integration run has been performed.

Generated-data runs and checks on 2026-11-30:

- Native-mode validation passed at `runs/run-20261130-native-final-validation/`: exit code 0, valid JSON, 1,000 expected duplicate groups and 2,000 members, 1.3 seconds. The native bar was not captured, so its visibility remains unverified.
- The estimator checks passed for warmup, 40-to-35-second countdown, stall suppression, indeterminate suppression, denominator reset, monotonic percentage clamp, pre-exit 99% cap, and strict schema rejection.
- The JSONL adapter path was exercised against `fake-engine-test/dup` (mock only, not Czkawka): eight events parsed, two indeterminate events carried no ETA, a deliberate stall produced a stale status with ETA cleared, and exit code 0 produced a valid completed result record. Artifacts are at `runs/run-20261130-jsonl-protocol-mock/`.
- The stock-engine guard rejected `--json-progress` before creating a run directory (exit code 2). The option value must use `--progress-option=--json-progress` so argparse accepts the leading dashes.

Build remains blocked by local tooling: C: had about 7.61 GiB free on 2026-11-30, but this host still has no linker or Windows SDK and Cargo dependencies have not been downloaded. Build the isolated source only after a supported linker is available, then validate real engine events, stages, stalls, completion, and duplicate-result correctness on generated data.
