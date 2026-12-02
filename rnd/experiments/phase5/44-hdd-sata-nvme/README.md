# Phase 5 item 44 — HDD, SATA SSD and NVMe

## State

Harness built; not run. This test requires three explicitly selected, dedicated benchmark volumes. It refuses to infer media type from drive letters.

## Requirements and safety

- The selected volumes must map one-to-one to distinct physical disk UniqueIds.
- Windows Storage cmdlets must report one unambiguous partition and matching `Get-PhysicalDisk.UniqueId`.
- The HDD must report `MediaType=HDD`; the SATA SSD must report `MediaType=SSD` and `BusType=SATA`; the NVMe SSD must report `MediaType=SSD` and `BusType=NVMe`.
- Each volume must have at least 1 GiB free. The explicit `-ConfirmDedicatedBenchmarkVolumes` switch is required.
- The harness writes uniquely named generated fixtures at each selected volume root and never deletes them.

If a drive cannot be uniquely classified, it records `NOT_AVAILABLE_OR_MAPPING_FAILED` and starts no scans. Each available volume receives identical generated duplicates and unique controls. Three rounds use randomized media order; the script captures binary identity, exact CLI arguments, stdout/stderr, exit code, duration, CPU, peak memory, validated SHA-256 membership and per-device median/range/spread. OS file-cache state is uncontrolled.

## Procedure after the full suite is built

On a dedicated test machine, supply explicit letters:

`Run-Experiment44.ps1 -HddDrive E: -SataSsdDrive F: -NvmeDrive G: -ConfirmDedicatedBenchmarkVolumes -RunAfterSuiteBuild`

Replace the letters only after independently confirming they are disposable benchmark volumes.
