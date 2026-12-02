# Phase 5 item 43 — Controlled memory pressure

## State

Harness prepared; not run. It refuses to scan under pressure unless the caller explicitly asserts this is a non-production test host. Do not run this experiment on a server or workstation that is handling live work.

## Safety limits

- Generated-only corpus: 50 duplicate groups plus 900 controls, 256 KiB each.
- Pressure helper commits and touches the requested allocation in a separate hidden PowerShell process, bounded to 128–2,048 MiB.
- The harness checks available physical RAM and requires at least 4 GiB to remain available before starting pressure.
- The helper has a 15-minute timeout and is signaled to release memory in a `finally` block.
- A measurable fall in available memory must confirm the pressure condition before the pressured scan is accepted.
- Nothing is deleted or modified outside this experiment's generated fixture/evidence.

## Procedure after suite build

1. Prepare the corpus: `Run-Experiment43.ps1 -Mode Prepare -RunAfterSuiteBuild`.
2. On a dedicated non-production test machine only, run `Run-Experiment43.ps1 -Mode Scan -RunId <id> -ConfirmNonProductionHost -RunAfterSuiteBuild`.

The output compares one validated baseline scan and one validated scan during memory pressure. It records available RAM before/during/after, helper allocation status, CPU time, peak working set, duration, result JSON and correctness. This is a controlled case study, not a production safety claim.
