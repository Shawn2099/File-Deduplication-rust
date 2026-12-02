# Progress runner

`Run-Czkawka-Monitored.py` has two modes. It is a separate experiment runner; it does not change the active Experiment 57 scan.

## 1. Native Czkawka stage bar

Run from a visible PowerShell console. The runner leaves Czkawka's standard streams attached to that console and writes telemetry into a new run folder:

```powershell
python "C:\Dedup-Development\experiments\58-progress-and-eta\Run-Czkawka-Monitored.py" run `
  --mode terminal `
  --root "C:\" `
  --minimum-free-gib 2
```

The native bar reports the current stage and visual completion when Czkawka knows the stage total. This mode does not claim a numeric percentage or ETA. Keep this console open to see the bar. A second PowerShell window can display telemetry and progress files with:

```powershell
python "C:\Dedup-Development\experiments\58-progress-and-eta\Run-Czkawka-Monitored.py" watch `
  --run-dir "C:\Dedup-Development\experiments\58-progress-and-eta\runs\<run-folder>"
```

## 2. Numeric stage percentage and ETA

The runner accepts newline-delimited JSON progress events from a compatible engine. It verifies the explicitly supplied option against the installed executable's `dup --help` before starting any scan:

```powershell
python "C:\Dedup-Development\experiments\58-progress-and-eta\Run-Czkawka-Monitored.py" run `
  --mode jsonl `
  --progress-option=--json-progress `
  --root "C:\" `
  --minimum-free-gib 2
```

The current installed Czkawka 12.0.2 does **not** advertise `--json-progress`, so this mode intentionally refuses to launch with that binary. A separate upstream 12.0.2 source checkout and patch are prepared under this experiment; build notes are in `BUILD-NOTES.md`. The strict parser accepts only top-level `type=progress` events matching the patched schema. It uses Czkawka's supplied stage and overall percentages, honors `is_indeterminate`, validates counters, resets ETA when stage or denominator changes, and hides ETA after 30 seconds without counter movement. A five-second EWMA warmup avoids an early guess. Stage progress remains capped at 99% until the engine exits successfully. Whole-scan ETA is deliberately omitted.

Each run writes `run.json`, `status.json`, `metrics.csv`, `progress.jsonl`, `stdout.txt`, and `stderr.txt`. The runner refuses to overlap an existing `czkawka_cli.exe`, excludes its own run folder from the scanned tree, has no delete/move options, and sends a console break if the root volume falls below the configured free-space reserve.

## Current limitation and validation

The native terminal-mode runner completed on `generated-data/native-progress`: 1,000 generated duplicate groups and 1,000 unique files; engine exit code 0; valid 606,018-byte result JSON; exactly 1,000 duplicate groups and 2,000 members observed. The run directory is `runs/run-20261130-000424/`. It used a one-off 1.95 GiB free-space floor because the host already had less than 2 GiB free; the production default remains 2 GiB. The runner's `progress_state` is correctly `unavailable` in terminal mode, and no numeric ETA was claimed. The inherited TTY path was used, but no terminal-frame transcript was captured, so visible native-bar rendering remains unverified.

The Python estimator was exercised with synthetic progress events: it reported 10% then 20%, estimated 40 seconds remaining at a measured 200 bytes/second, counted down to 35 seconds after five seconds, hid ETA after a stall, and returned no ETA for an indeterminate stage. Additional checks covered malformed-event rejection, denominator changes, and the 99% pre-exit cap. This verifies Python-side logic only; it does not substitute for a live Czkawka JSONL event stream.

The runner's JSONL process path was exercised with `fake-engine-test/dup`, an explicitly labeled protocol mock rather than Czkawka. It emitted eight valid events, including two indeterminate stages, a determinate hashing stage, and a deliberate 2.5-second stall. The run recorded ETA-bearing events, a stale status sample with no ETA, and then a completed status only after exit code 0; its result JSON was valid. Artifacts are in `runs/run-20261130-jsonl-protocol-mock/`. This validates pipe handling and telemetry persistence, not the Rust patch or a real duplicate scan.

## Online research used for the design

- Czkawka's core progress API exposes stage, entry, and byte counters and explicit indeterminate-stage handling: [Czkawka core instruction](https://github.com/qarmin/czkawka/blob/f9be31f586f9473a91b9fe3785b7ba76ddaecf44/instructions/Instruction_Core.md).
- The `indicatif` library exposes `eta`, `per_sec`, and `reset_eta`, and its estimator accounts for stalls: [`ProgressBar` API](https://docs.rs/indicatif/latest/indicatif/struct.ProgressBar.html), [estimator source](https://docs.rs/indicatif/latest/src/indicatif/state.rs.html).
- Microsoft's guidance says not to combine indeterminate progress with percent/ETA, not to show 100% before completion, to refresh ETA at least every five seconds, and to avoid false precision: [Windows progress-bar guidance](https://learn.microsoft.com/en-us/windows/win32/uxguide/progress-bars).

The adapter follows those rules: ETA is stage-only and approximate; indeterminate or stale stages have no ETA; progress events are recorded individually; status files refresh every five seconds; and scan completion is reported only after a successful process exit.

Numeric stage percentage and ETA remain unvalidated with a live engine. They require building the isolated Czkawka 12.0.2 JSONL patch, confirming `--json-progress` in that binary's help, then running JSONL mode on generated data. Rust 1.94.1 is installed and its Cargo bin directory is on the user PATH. The host still lacks a linker and cached Cargo dependencies; C: had about 7.61 GiB free on 2026-11-30. The generated fixture and run artifacts contain only generated files.

The stock-engine JSONL guard was run with `--progress-option=--json-progress`; it exited with code 2 before creating a run directory because installed help does not advertise the option. The `=` form is required by argparse for option values that themselves begin with `--`.
