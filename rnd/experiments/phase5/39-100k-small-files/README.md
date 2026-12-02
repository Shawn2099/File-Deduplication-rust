# Phase 5 item 39 — 100,000 small files

## State

Harness prepared; not run. `Prepare` generates a timestamp-independent, GUID-named corpus; `Scan` performs one result-validated measurement. The run requires the same parameter values as preparation.

## Default corpus

- 100,000 generated 4 KiB files (about 391 MiB of payload)
- 500 exact duplicate groups (1,000 members)
- 99,000 unique controls
- independent SHA-256 membership manifest

Preparation checks available free space for 120% of the nominal data plus a configurable reserve (default 2 GiB). It refuses to overwrite any existing run folder. Generated fixtures are retained for audit and are never deleted by the script.

## Procedure after the suite is built

1. `Run-Experiment39.ps1 -Mode Prepare -RunAfterSuiteBuild`
2. `Run-Experiment39.ps1 -Mode Scan -RunId <printed-id> -RunAfterSuiteBuild`

Metadata is stored beside (not inside) the scanned `corpus` directory. Before each scan the harness rehashes every generated file and checks the complete corpus inventory against the SHA-256 manifest.

The scan records the binary hash/version, exact CLI arguments, stdout/stderr, duration, process CPU time, peak working set, result size/hash, exit code and full expected-vs-actual membership comparison. A single run is descriptive only; it does not establish a performance winner.
