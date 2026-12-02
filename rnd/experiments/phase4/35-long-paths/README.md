# Phase 4 item 35 — Windows long paths

## State

Harness built; not run. It is gated until all harnesses are built and the user authorizes execution.

## Design and safety

The script creates a fresh fixture under this experiment folder with a short-path positive control and an identical pair nested until its absolute paths exceed 260 characters. It uses ordinary Windows/.NET paths and does not enable long-path policy, change registry settings, or use `\\?\` prefixes that could bypass the behavior under test. If fixture creation itself fails, that is recorded as an API/environment limitation and the short-path control still runs.

Only the generated fixture is scanned. Results are validated against SHA-256 membership; reported path existence, sizes, group hashes, exit code, JSON validity/hash, stdout/stderr and actual path lengths are captured. Nothing is deleted automatically.
