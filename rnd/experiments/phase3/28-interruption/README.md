# Phase 3 item 28 — interrupted scan classification

## State

Harness built and audited; **not run**. The early-interruption check already exists in experiment 11; this is a planned follow-up for controlled early, middle and late termination. Run it only after all test harnesses are built and the user authorizes the suite.

## Design

Create one generated 256 MiB file pair and independently verify its SHA-256 equality. First measure a complete cache-disabled scan. Then launch fresh scans with unique output paths and terminate only the exact child process at planned fractions of the baseline duration. Record whether each process completed before termination, exit status, elapsed and process CPU time, peak working set, JSON presence/parseability/bytes/hash, stdout and stderr. An interrupted scan is always classified incomplete, even if a parseable JSON file exists. If the baseline is too short to create useful interruption windows, record the case as not achieved instead of claiming success.

The fixture is generated under this experiment folder and is never deleted automatically. No destructive Czkawka flags are used. The process PID is captured and only that child process is stopped.
