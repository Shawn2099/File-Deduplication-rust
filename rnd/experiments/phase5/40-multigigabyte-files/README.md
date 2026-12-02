# Phase 5 item 40 — Multi-gigabyte exact duplicate pair

## State

Harness prepared; not run. Default file size is 2 GiB per member, 4 GiB total. The output data root must already exist and have enough free space.

## Procedure after the suite is built

1. Choose/create a dedicated test-volume directory. Do not use a production data volume.
2. `Run-Experiment40.ps1 -Mode Prepare -DataRoot <test-volume-directory> -RunAfterSuiteBuild`
3. `Run-Experiment40.ps1 -Mode Scan -DataRoot <same-directory> -RunId <printed-id> -RunAfterSuiteBuild`

The script requires at least 1 GiB per file, checks available free space against 2.2 times the file size plus a 1 GiB reserve, creates one generated file and copies it to its duplicate, then verifies both against SHA-256 ground truth before scanning. It never deletes generated data. The scan records exact arguments, engine version/hash, exit code, duration, process CPU, peak working set, JSON size/hash, and validated group membership. One measurement is descriptive; repeated randomized performance comparisons belong to item 41.
