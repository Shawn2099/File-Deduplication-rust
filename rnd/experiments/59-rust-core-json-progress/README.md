# Experiment 59 - Rust Czkawka core JSON scan

This experiment builds a read-only Rust wrapper around the pinned Czkawka 12.0.2 `czkawka_core` crate. It scans recursively with the core's hash method, which uses file size, a partial prehash, and a full-file BLAKE3 hash. The wrapper has no deletion or move code and sets the core delete method to `None`.

The only final result artifact is `results.json`. The wrapper streams flushed JSON Lines progress events to `progress.jsonl` while the scan runs. Progress includes Czkawka's stage, label, counters, stage percentage, and overall percentage; percentages are null for indeterminate stages. The output directory is automatically excluded from the scan. Add `--exclude PATH` for other intentional exclusions.

## Build

From this directory, with Rust 1.94.1 and the Windows MSVC linker/SDK installed:

```powershell
$env:CARGO_TARGET_DIR = Join-Path $PWD 'build'
cargo build --release
```

The wrapper depends on the local source pinned under `experiments/58-progress-and-eta/czkawka-12.0.2/`; the original installed CLI binary is not changed.

## Run

```powershell
& '.\build\release\czkawka-core-json-progress.exe' `
  --root 'C:\' `
  --threads 0 `
  --exclude 'C:\Dedup-Development\experiments\59-rust-core-json-progress' `
  --output-dir '.\runs\run-c-drive'
```

`--threads 0` uses all available CPU threads, matching Czkawka CLI semantics. Use another thread count to limit CPU use. Because this experiment calls the core API directly, its default minimum file size remains zero and includes empty files. The core API's public setter clamps an explicit zero minimum to one byte, so this wrapper leaves that setting unchanged.

Hard links are included as separate paths to satisfy the all-path scan request; they are not extra data copies, so `duplicate_bytes_by_extra_path` is not a recoverable-space estimate. Czkawka warnings/errors are included in the result; a scan with warnings is marked `completed_with_warnings`.

## Research and option choices

- Czkawka's CLI reference documents `HASH` as the reliable duplicate method and BLAKE3 as the recommended fast, cryptographic hash. It also documents the size/prehash/full-hash pipeline and thread-count semantics: [upstream CLI instructions](https://github.com/qarmin/czkawka/blob/f9be31f586f9473a91b9fe3785b7ba76ddaecf44/instructions/Instruction_CLI.md).
- The Czkawka core integration guide shows direct `DuplicateFinder` API use, and explains that hash comparison follows size grouping and prehash filtering before full hashing: [upstream core instructions](https://github.com/qarmin/czkawka/blob/f9be31f586f9473a91b9fe3785b7ba76ddaecf44/instructions/Instruction_Core.md).
- The exact installed Czkawka 12.0.2 binary's `dup --help` was also inspected before selecting `Hash`, `Blake3`, and thread count 0.
- Cache use is disabled for this census run to avoid relying on prior cache entries and to keep scan side effects limited to this experiment's output folder. The core's built-in size and prehash filters still reduce full-file hashing work.

## Current status

Prepared on 2026-11-30. Rust 1.94.1, MSVC x64 tools, and the Windows 11 SDK are now installed. The wrapper has not been compiled or run. C: has about 1.54 GiB free after installing Build Tools; there is no other ready drive. This is below the 2 GiB scan reserve and insufficient headroom for Cargo dependency and target artifacts. Do not start the build or C: scan until at least 8 GiB is free or a second build volume is available. Then build, validate generated group membership against independent SHA-256 ground truth, and only then run the explicitly requested read-only C: scan.
