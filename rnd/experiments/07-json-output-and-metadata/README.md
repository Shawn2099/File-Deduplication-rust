# Experiment 07 — Output formats and per-file attributes

The corrected scan wrote compact JSON (`-C`), pretty JSON (`-p`), and human-readable output (`-f`) in one run. Compact and pretty JSON parsed to the same data; compact output was one line. The JSON objects expose four per-file fields: `path`, `modified_date`, `size`, and `hash`. On this fixture, paths existed, sizes matched disk, timestamps matched UTC Unix seconds, and BLAKE3 hashes were 64-character lowercase hex and uniform within groups. The human report has no full digest values.

`-N` suppressed result listings. `-M` suppressed message output while results remained; the normal `-N` run's separate output behavior is captured in stdout artifacts. Full schema checks: `revalidation/schema-validation.json`. See [result schema](../../reports/CZKAWKA_RESULT_SCHEMA.md).
