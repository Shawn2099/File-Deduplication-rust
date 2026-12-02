# Experiment 10 — 5,000-file correctness and thread sweep

Generated corpus: 5,000 files, 20,480,000 bytes, including 100 exact 4,096-byte duplicate pairs and 4,800 unique controls. Independent SHA-256 ground truth was compared with Czkawka `HASH`/BLAKE3 results at thread settings 1, 2, 4, and 0.

Every run exited 0 and reported exactly 100 groups / 200 files, with all expected path groups found, zero false positives, zero repeated paths, matching file sizes, and the expected JSON attributes. Times were approximately 2.03–2.25 s; four single trials do not establish a meaningful thread winner.

The full candidate export is [`revalidation2/duplicate-inventory.json`](revalidation2/duplicate-inventory.json), with a flat CSV beside it. Each row preserves Czkawka's fields and includes independent SHA-256, existence, and actual-size checks. Raw JSON per thread count, manifest, metrics, and output hashes are in `revalidation2/`.
