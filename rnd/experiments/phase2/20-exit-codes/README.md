# Phase 2 item 20 — exit-code and false-success behavior

## State

Harness built and audited; **not run**. It waits for the complete test-build suite and explicit user authorization.

## Planned probes

On generated folders only, capture exit code, stdout, stderr, and JSON for: duplicates with `-W` (expected 0), duplicates without `-W` (expected 11), no duplicates (expected 0), invalid hash value `SHA256` (expected 2), invalid minimum size `0` (expected 2), nonexistent scan root (previously observed 0 plus critical diagnostic and `{}` JSON), and nonexistent output parent (previously observed 0 plus error and no JSON).

The last two cases are deliberately classified as incomplete even though the engine exits 0. The harness asserts the expected empty/missing JSON and critical/error diagnostics, so code 0 is never counted as successful completion by itself. Access-denied and process-interruption handling remain separate tests because this harness cannot safely force either condition without a dedicated isolated account/termination fixture.
