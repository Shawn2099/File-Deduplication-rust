# Experiment 04 — Large-file scans

The legacy experiment ran 64, 256, 512, and 1024 MiB pairs, but its script deleted the generated corpus on completion. The old JSON and metrics remain, but the original data cannot be independently rechecked. The old runner has been changed to retain future corpora and to refuse destructive reset.

The clean revalidation uses generated 64 MiB and 256 MiB pairs (four files, 640 MiB total), `-m 1 -s HASH -t BLAKE3 -T 0 -H -N -W`, and independent SHA-256 manifests. Both sizes produced exactly one expected two-file group; paths, sizes, SHA-256 equality, and BLAKE3 uniformity passed. Recorded times were 0.201 s and 1.267 s after file generation, with the Windows OS cache uncontrolled. These are warm-cache observations, not cold-disk throughput claims.

See `revalidation/metrics.json`, `sha256-ground-truth.json`, and `raw/`. Legacy metrics are retained separately at the experiment root and should not be mixed into the verified revalidation.
