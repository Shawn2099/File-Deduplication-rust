# Experiment 11 — flags and SHA-256 ground truth

Generated-only corpus, Czkawka CLI 12.0.2, Windows. Run with `powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\experiments\11-flag-correctness\Run-Lab.ps1` from the workspace. No original files are read. Script creates deterministic generated data and records raw stdout/stderr/JSON, command lines, exit codes, durations, a SHA-256 manifest, and raw-output hashes.

`-m 0` and invalid hash are intentionally negative parser probes. Three hash types, four thread counts, exclusion/include filters, JSON modes, exit handling, and cache modes are run. Dataset includes 1-byte and 8-byte files, empty files, modified files, same-size/different-content control, 32 KiB duplicates under different names, and a 300,000-byte duplicate pair.

Link attempts are documented in `../reports/CORRECTNESS_VERIFICATION.md`. The current result is scoped to one accessible volume; there is no accessible `D:` volume in the execution environment.
