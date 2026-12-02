# Phase 2 item 19 — combined CLI flags

## State

Harness built and audited; **not run**. It is gated until the rest of the test suite is built and the user authorizes execution.

## Coverage

A generated two-root fixture contains exact duplicate pairs at the root and in nested folders, plus pairs under an excluded directory, `.tmp` files, wildcard-matched folders, and allowed `.bin` extensions. The planned invocations cover:

- Repeated `-d` roots with `-H`, `-T`, `-N`, `-W` and all three output-file formats (`-C`, `-p`, `-f`) together.
- Repeated roots combined with `-e`, `-P`, `-x` and `-E`, checked against the filtered SHA-256 ground truth.
- `-R` combined with extension exclusion and JSON output.

The script verifies every option against the installed `dup --help` before it creates the fixture or launches a scan. Each command has fresh result paths and independent expected-membership checks. The combined compact/pretty/text outputs are all parsed or inspected against expected paths; all result groups are checked for unique paths, consistent BLAKE3, and on-disk sizes. `-N` is checked against stdout result-path leakage. It does not use destructive flags.
