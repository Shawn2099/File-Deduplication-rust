# Czkawka duplicate CLI exit-code reference

Observed against Czkawka 12.0.2 on generated data. Raw evidence: experiment 01 command log and experiment 11 `run-matrix.json` plus `raw/*.stderr.txt`.

| Exit | Verified meaning | Caller handling |
|---:|---|---|
| 0 | Normal completed scan with no qualifying duplicates; also completed with duplicates when `-W` is used. **Also observed on two error paths:** nonexistent scan root produced `{}` plus a critical message, and an invalid output parent produced no JSON plus an error message. | Do not interpret 0 as sufficient success. Require every root to exist before launching; create the result parent in advance; then require process completion, a new parseable JSON file, and absence of critical diagnostics. |
| 2 | Invalid CLI invocation/argument: verified with unsupported hash type `SHA256` and minimum size `0`. | Treat as invocation/configuration failure; preserve stderr. |
| 11 | Scan completed and found duplicates when `-W` is omitted. | Either pass `-W` and infer findings from validated output, or explicitly classify 11 as “completed with findings.” |

These are the exit values verified here, not an exhaustive promise for every filesystem/runtime failure. An explicit access-denied traversal was not achieved; process interruption produced no exit code in the harness. Later-stage interruption, other I/O errors, and malformed-output paths need separate classification. Never treat every nonzero result as equivalent to scan failure, and never accept a nonzero run's JSON as complete without validation.
