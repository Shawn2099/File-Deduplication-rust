# Phase 2 item 18 — JSON, text, console and error output

## State

Harness built; not run. The user requested that the remaining experiment harnesses be completed before any of them are run.

## Question

Do compact JSON, pretty JSON, formatted text, normal console results and `-N` console suppression preserve the generated duplicate membership? Are malformed JSON and CLI diagnostics detected correctly?

## Generated-only cases

- One three-file exact duplicate group with spaces and Unicode in file and folder names.
- One same-size/different-content negative pair.
- Compact JSON (`-C`), pretty JSON (`-p`) and human-readable text (`-f`) runs, each saved to a unique path.
- Console output with results enabled and a `-N` run where results must not be printed to the console.
- A local truncated-JSON parser check; this is a validator test and is not represented as an engine-produced malformed file.
- A supported-but-invalid SHA-256 engine hash type (the CLI supports BLAKE3, CRC32 and XXH3 only) and a generated missing-root probe, to preserve stdout/stderr and exit behavior.

Each normal output is checked against an independent SHA-256 fixture manifest. The script records the exact arguments, stdout, stderr, exit code, duration, result-file size, and validation outcome for every invocation. It verifies the installed executable's help before running and is protected by `-RunAfterSuiteBuild`.

The missing-root control is expected to demonstrate the previously observed Czkawka 12.0.2 behavior: exit code 0 can coexist with a critical diagnostic and an empty JSON object. Callers must reject this as a successful scan. No original files are read or modified; no destructive engine option is used.
