# Experiment 08 — Concurrent and interrupted scans

Three concurrent scans of the same 144-file generated corpus used separate cache and JSON paths, `-T 2 -u -N -W`. All exited 0, produced parseable JSON with the same one group/96 identical files, and created persistent cache files. Total elapsed time for the concurrent batch was about 0.49 s. `-N` did not suppress cache-status messages from stdout.

Interruption evidence is in [experiment 11](../11-flag-correctness/interrupt-probe.json): a live process was killed after 150 ms while scanning generated files; no JSON file existed at that point. Later-stage interruption and partial JSON remain unverified. Verified run details are in `revalidation3/metrics.json` and `revalidation3/raw/`.
