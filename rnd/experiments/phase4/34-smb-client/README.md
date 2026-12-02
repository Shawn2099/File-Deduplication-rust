# Phase 4 item 34 — workstation SMB client scan

## State

Harness built; not run. The server-side self-UNC positive control exists in `experiments/34-smb-share-scanning/`; this follow-up tests client workstation access using the current Windows logon context.

## Safety and scope

The default share root is the explicitly tested `\\10.10.153.208\aam_test`, but it can be overridden. The script only tests connectivity to that root, creates one uniquely named generated folder beneath it, and scans only that folder. It does not enumerate the share, mount a drive, request credentials, write to any other share folder, or delete the generated fixture. Scanner output and a manifest are saved locally.

If the share is unavailable or the current user cannot create a new folder, the run records that condition and stops before scanning. Successful output is checked against independent SHA-256 ground truth; exit code alone is not treated as success.
