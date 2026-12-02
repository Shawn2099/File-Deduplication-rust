# Experiment 01 — Basic detection and minimum-size behavior

**Status:** revalidated with preserved generated data on Czkawka 12.0.2. Revalidation artifacts are in `revalidation/`; the original files remain for historical comparison.

## Question

Does `dup` with `-s HASH -t BLAKE3` find byte-identical files across names, extensions, folders and nesting, and what does the minimum-size default omit?

## Revalidation

Scanned the generated corpus with `-m 1` and with the installed default. Both scans used `-H`; output was saved to unique JSON files and `-N -W` was used. The full run returned four groups and nine files: pairs of 70 B, 99 B, and 324 B, plus a three-file group of 65,536 B. The default returned only the 65,536 B group. All reported paths and sizes are retained in the JSON.

The existing corpus has 12 files and 737,654 bytes per the original results record. Older README claims of 15 files, 0.8 MB, and two default groups did not match the actual fixture/results and are superseded by these revalidation outputs.

## Evidence

- `revalidation/raw/full-min1.json` and `default-minimum.json`
- [`revalidation-01-07-summary.json`](../revalidation-01-07-summary.json) (corrected summary)
- [`revalidation-01-07-first-pass-summary.json`](../revalidation-01-07-first-pass-summary.json) (preserved first pass with helper bugs)
- `results.json`, `metrics.json`, and `commands.txt` (historical first run)

Conclusion: always set the intended minimum explicitly. `-m 1` includes small non-empty files; empty files remain excluded because zero is invalid.
