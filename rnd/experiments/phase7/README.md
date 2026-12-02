# Phase 7 — Deployment and release test plans

**State:** plans drafted; execution is blocked until a buildable application and installer exist. Tests use clean disposable Windows VMs or snapshots, never the developer's working installation. Preserve installer hashes, OS/build, account type, antivirus state and exact steps for every run.

## 51 — Portable launch

Run the portable package from a path containing spaces, a non-ASCII path, a removable volume and a read-only location. Confirm first launch, configuration/history placement, logging, scan, export and Explorer reveal. Confirm no hidden service, scheduled task, network request or writes beside the executable unless specified. Repeat as standard user and after reboot.

## 52 — Installer, shortcuts and upgrade

On clean x64 Windows, install per-user and per-machine if both are offered. Verify signature/hash, destination, shortcuts, file associations (if any), uninstall entry, permissions, upgrade over the prior release, rollback on interrupted install, and that user history/config survives or migrates according to documented policy. Verify no optional bundled components are added silently.

## 53 — Clean-machine dependency and antivirus behavior

Use a VM without Go, Fyne, Czkawka or developer tools installed. Check launch, detection engine availability, first-run and offline operation. Test with current Windows Defender defaults and one representative third-party antivirus in a snapshot. Record detections and vendor submission status; do not disable protection or whitelist the build to force a pass. Any required exception or false positive blocks release pending review.

## 54 — Uninstall and residual-data handling

Install, perform a generated-only scan and export, then uninstall through Windows Settings and the uninstaller. Verify binaries/shortcuts are removed and document any retained local configuration, logs, history or exports. User data must not be removed without a clearly documented, explicit choice. Reinstall and verify intended history migration.

## 55 — Offline operation and network behavior

On a network-isolated VM, install and run scans of generated local data; verify core detection/export works offline. Capture outbound connections with OS tooling in a disposable VM and explain any required platform traffic. Dedup itself must not transmit paths, file contents, hashes, history or scan results. Do not test against real private files.

## 56 — Dependency, license and release artifact review

Generate a complete dependency/SBOM inventory for Go modules, Fyne, bundled Czkawka binaries and transitive components; verify versions, licenses, notices, architecture, provenance, hashes and update ownership. Scan release artifacts, verify signatures and reproducible build metadata where supported, inspect installer contents, and ensure logs/results/config are excluded from the package. Release requires a reviewer sign-off with unresolved vulnerabilities and license obligations listed.

## Evidence bundle

For each item retain VM image/version, snapshot ID, test account privilege, installer/package SHA-256, command/UI steps, logs, screenshots for visual claims, network capture where applicable, expected/actual results and pass/fail/block reason. A deployment test is not passed by a developer-machine smoke test.
