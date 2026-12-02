# Phase 4 item 33 — removable-drive disconnect and letter change

## State

Harness built; not run. It is gated until all planned harnesses are built and the user authorizes execution. This case requires the user to be physically present with a dedicated removable test volume.

## Safety and procedure

The script requires a drive letter and verifies the volume is removable with at least 2 GiB free. It writes one generated 128 MiB payload and a byte-identical copy under a unique new folder, then scans only that folder. A completed baseline is required before the disconnect probe. The script never calls an eject/unmount API and never assigns a drive letter. At its prompt, the user manually disconnects the dedicated volume, then reconnects it and may manually assign a different letter. All original volume contents remain outside the scan root.

It records volume identity, before/after readiness and drive letter, exact commands, exit codes, stdout/stderr, duration, JSON validity/hash and whether disconnect/reconnect/letter-change were observed. It rescans only after the original volume identity is uniquely matched; ambiguous identity is recorded as unavailable rather than guessed.
