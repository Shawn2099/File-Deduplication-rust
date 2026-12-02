# Dedup --- Product & Engineering Plan

## 1. Product overview

**Dedup** is a Windows desktop application that finds exact duplicate
files across multiple drives and folders. Its goal is to make duplicate
discovery simple, reliable and safe for non-technical users.

**Product principle:** Find duplicates, explain the results, and leave
all file-management decisions to the user.

**System-drive safety:** A default scan of `C:` is user-data-only. It
must not traverse Windows, application, or other protected system
locations, and it must not present their files as duplicate candidates.
Dedup has no delete or modify action.

## 2. What the application will do

Users can select:

-   All available drives.
-   Specific drives (for example, C:, D: or E:).
-   Individual folders.
-   Multiple folders across different drives.
-   Any combination of drives and folders.

All selected locations are scanned together, so duplicates across
different locations appear in the same group.

When the user selects `C:`, Dedup resolves that choice to approved user
data folders under Windows user profiles (such as Desktop, Documents,
Downloads, Pictures, Music and Videos), plus any custom folders the user
selects. It excludes `Windows`, `Program Files`, `Program Files (x86)`,
`ProgramData`, profile `AppData`, `System Volume Information`,
`$Recycle.Bin`, `Recovery`, and operating-system files at the volume root.
These protected locations cannot be added through an all-`C:` selection
or an overlapping parent folder. The scan summary must disclose excluded
locations. A separately selected custom folder must be rejected if it is
inside a protected location.

**Example:** If the same file exists in `D:\Documents` and `E:\Backup`,
Dedup should show both paths in one duplicate group.

## 3. Main application features

### A. Scan

-   Select drives and folders.
-   Scan multiple locations together.
-   Show scan progress and statistics.
-   Allow scan cancellation.
-   Report inaccessible locations and scan errors.
-   Support repeat scans.
-   Default `C:` selection to user data and explain that Windows/system
    and application locations are excluded.

### B. Results

-   Display duplicate files in groups.
-   Show full file paths and filenames.
-   Show file size, extension and timestamps.
-   Show duplicate group and copy counts.
-   Calculate potentially recoverable storage.
-   Sort and filter by size, extension, drive and folder.
-   Double-click a result to reveal that exact file in Windows Explorer.

Recoverable space calculation:

`(number of copies - 1) × file size`

This is an estimate of space recoverable if all but one copy were
removed. Dedup itself will not remove files.

### C. Activity and history

-   Store previous scan records.
-   Show scan date, duration and selected locations.
-   Preserve scan statistics and result references where practical.
-   Allow users to run a scan again.
-   Maintain application and scan error logs.

### D. Reports and exports

-   Export results to CSV.
-   Export structured results to JSON.
-   Generate PDF reports.
-   Include scan details, duplicate groups, paths, sizes and summary
    statistics.

## 4. Proposed technical architecture

  Component                    Technology
  ---------------------------- -----------------------------------------------
  Programming language         Go
  Desktop GUI                  Fyne
  Duplicate detection engine   Czkawka CLI
  Hash algorithm               BLAKE3
  Configuration                TOML
  Engine output                JSON
  Logging                      Go `slog`
  Scan history                 Local JSON files
  Installer                    Inno Setup
  Target platform              Windows 10/11 (compatibility to be validated)

### Application flow

``` text
Fyne GUI
  |
  v
Go Application Controller
  |-- Scan lifecycle and cancellation
  |-- Process management
  |-- Configuration and error handling
  |
  v
Czkawka CLI
  |-- Directory traversal
  |-- File-size filtering
  |-- Prehashing and full hashing
  |-- Cache management
  |-- Duplicate grouping
  |
  v
Go Results and Metadata Layer
  |-- JSON parsing
  |-- Windows file metadata
  |-- Duplicate statistics
  |-- Exports and history
```

**Architectural principle:** Do not implement a second
duplicate-detection engine. Czkawka should perform scanning, hashing,
caching and duplicate grouping. Go should orchestrate the engine and
prepare data for the user interface.

Keep Czkawka behind a Go engine interface so it can be replaced later
without rewriting the whole application.

## 5. Implementation requirements

  Area                   Requirements
  ---------------------- ---------------------------------------------------
  Drive discovery        Detect available drives and relevant drive types
  Folder selection       Native Windows folder picker
  Path handling          Normalize paths and handle overlapping selections
  Engine integration     Execute Czkawka and parse its verified output
  Cache management       Persistent cache with tested correctness
  Results model          Organize duplicate groups and individual files
  Metadata               Retrieve Windows timestamps and file attributes
  Statistics             Calculate duplicate counts and recoverable space
  History                Store previous scan information locally
  Export                 CSV, JSON and PDF
  Explorer integration   Reveal the selected file in Explorer
  Logging                Record scans, errors and application activity
  Packaging              Bundle the engine and create a Windows installer

## 6. Explicitly out of scope for V1

  Not included                        Reason
  ----------------------------------- -----------------------------------------
  Automatic file deletion             Safety and user control
  Moving or quarantining files        Keep the application read-only
  Cloud accounts or synchronization   Unnecessary infrastructure
  Web dashboard                       V1 is a desktop application
  PostgreSQL or Redis                 No server-side infrastructure is needed
  REST API                            No external service requirement
  AI-based duplicate detection        Exact matching is sufficient
  Similar-image detection             Possible future feature
  Similar-file detection              Outside exact duplicate detection
  Duplicate-folder detection          Future enhancement
  Hard-link creation                  Would modify the filesystem
  Scheduled scans                     Consider after V1
  User accounts and subscriptions     Not required for initial release

## 7. Current experimental programme

**Current stage: Research and validation.** Do not begin full
application development until the engine and its behaviour have been
sufficiently validated.

### Phase 1 --- Initial engine experiments

1.  Basic exact duplicate detection.
2.  False-positive and edge-case testing.
3.  Cross-drive comparison.
4.  Large-file performance.
5.  Persistent cache performance and correctness.
6.  Recursive scanning and exclusions.
7.  JSON output and metadata availability.
8.  Concurrent and interrupted scans.
9.  Windows permissions and drive failures.
10. Large-scale stress testing.

### Phase 2 --- CLI flags and combinations

11. Inventory all duplicate-detection CLI flags, defaults and accepted
    values.
12. Compare supported hash algorithms.
13. Test hashing modes and prehash behaviour.
14. Test minimum file-size options and boundary values.
15. Test cache options and persistence.
16. Compare thread counts.
17. Test directory, path and extension exclusions.
18. Inspect JSON output and console/error output.
19. Test important combinations of flags.
20. Verify exit codes for duplicates, no duplicates, invalid arguments,
    access errors and interruptions.

Never assume a flag exists or infer its behaviour. Verify it against the
installed Czkawka version.

### Phase 3 --- Independent correctness verification

21. Compare Czkawka results against an independently generated
    ground-truth manifest.
22. Test same-size files with different contents.
23. Check hash consistency across repeated scans.
24. Verify cache correctness after file modifications.
25. Verify duplicate group completeness.
26. Validate JSON integrity and path correctness.
27. Test concurrent execution and cache safety.
28. Verify interrupted scans are not reported as completed.
29. Test hard links, symbolic links, junctions and sparse files.
30. Compare repeated runs for consistent results.

For ground-truth testing, independently calculate SHA-256 hashes and
compare the resulting duplicate relationships with Czkawka's
BLAKE3-based results.

### Phase 4 --- Windows filesystem behaviour

31. Compare NTFS and exFAT.
32. Compare HDD and SSD performance.
33. Test external drive disconnects, reconnects and drive-letter
    changes.
34. Test SMB/network share scanning. **Partial evidence (2026-11-29):** Czkawka 12.0.2 found a generated duplicate pair through the Server 2016 host's own published SMB UNC path; see [`experiments/34-smb-share-scanning/README.md`](experiments/34-smb-share-scanning/README.md). Workstation-to-share SMB authentication/access and broader network failure cases remain unverified.
35. Test long Windows paths.
36. Compare standard-user and administrator access.
37. Test junctions and symbolic links.
38. Test files locked by other applications.

Additional required safety case (supplemental to the original numbered
experiments): Verify the `C:` user-data-only boundary. Use a generated
directory tree with mock `Windows`, `Program Files`, `ProgramData`,
`Users\<user>\AppData`, user library folders and custom folders. Verify
that scope resolution includes only approved user data, the Czkawka
arguments contain no protected roots, and results contain no mock system
files. Selecting a protected path directly or through an overlapping
parent must be rejected and reported.

Additionally, run an explicitly authorized, read-only exploratory full
`C:\` scan on the development Windows 11 machine and the Server 2016 trial
box. This test intentionally traverses real Windows/system locations to
determine whether exact duplicates there are reported. Disable the cache,
use a fresh result path, never pass destructive engine options, never
delete or change any scanned file, and report only groups containing
protected-system paths. Keep this experiment separate from the V1 default
scope decision: full-volume discovery results do not automatically make
system files eligible for product results or manual removal advice.

### Phase 5 --- Performance optimisation

39. Test hundreds of thousands of small files.
40. Test multi-gigabyte files.
41. Benchmark thread scaling.
42. Measure cache size and repeat-scan performance.
43. Test memory pressure.
44. Compare HDD, SATA SSD and NVMe performance.

### Phase 6 --- Product behaviour

45. Verify recoverable-space calculations for groups of different sizes.
46. Validate file metadata and timestamp availability.
47. Determine what scan history must persist.
48. Compare rescans and classify missing, moved, renamed and modified
    files.
49. Test CSV, JSON and PDF report completeness.
50. Test handling of thousands of duplicate groups.

A missing file must not automatically be labelled deleted: it may have
been moved or renamed. Dedup does not delete files and cannot
independently know why a path disappeared.

### Phase 7 --- Deployment

51. Test portable execution.
52. Test installation and desktop shortcuts.
53. Test on a clean Windows machine without Go installed.
54. Check antivirus compatibility and false positives.
55. Verify uninstallation behaviour.
56. Confirm offline operation.

## 8. Important correctness and safety requirements

-   Exact duplicate detection only: files must have identical content.
-   No false-positive groups in controlled verification datasets.
-   No missed duplicates in controlled verification datasets.
-   Cache must not produce stale or incorrect results.
-   Multi-drive scans must compare all selected locations together.
-   Inaccessible locations and partial failures must be reported.
-   Interrupted scans must not be presented as completed scans.
-   Never modify or delete user files.
-   Never provide delete, move, quarantine or hard-link actions.
-   Enforce protected-system-path exclusions before invoking Czkawka and
    validate every returned path against the approved user-data roots.
-   A `C:` scan must never include Windows, application, or protected
    operating-system files in its scan roots or results.
-   Never run destructive engine commands.
-   Never disable antivirus or Windows security for testing.
-   Use generated test data and record commands, outputs, errors and
    exit codes.
-   Do not invent or claim measurements that were not collected.

## 9. Proposed V1 scope

### Included

-   Windows desktop application.
-   Exact duplicate detection.
-   Multi-drive and multi-folder scanning.
-   Read-only operation.
-   Grouped duplicate results.
-   File metadata.
-   Recoverable-space estimates.
-   Sorting and filtering.
-   Scan history and logs.
-   CSV, JSON and PDF exports.
-   Windows Explorer integration.
-   Local configuration.
-   Windows installer.

### Excluded

-   AI features.
-   Cloud integration.
-   Automatic deletion or file movement.
-   Similarity detection.
-   Network services or web dashboard.
-   Advanced scheduling and automation.

## 10. Development sequence after experiments

1.  Finalize the verified Czkawka CLI configuration.
2.  Build a Go command-line proof of concept around the engine.
3.  Validate Go output against independent test datasets.
4.  Implement the results and Windows metadata layer.
5.  Build the Fyne desktop GUI.
6.  Add history, logging, settings and exports.
7.  Package the application and engine with Inno Setup.
8.  Perform clean-machine, compatibility and release testing.

## 11. Release-readiness questions

Before V1 development and release, the experiments should establish:

1.  Is Czkawka reliable enough for production use?
2.  What exact CLI configuration should Dedup use?
3.  How should Windows drive and filesystem edge cases be handled?
4.  What information should be persisted for history and reporting?
5.  Can the application be distributed and run reliably as a commercial
    Windows installer?
6.  Are all bundled dependencies compatible with the intended
    closed-source commercial distribution?

Verify the exact licenses and redistribution obligations of every
dependency and bundled binary before release.

------------------------------------------------------------------------

**Product direction:** Keep Dedup focused on finding exact duplicate
files reliably across multiple locations and presenting the results
clearly. Prioritize correctness, performance, simplicity and user
control over a large feature set.
