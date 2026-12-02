# Findings — Experiment 01 (Basic detection)

**Verdict: PASS.** Czkawka 12.0.2 detects byte-identical content correctly across
different names, different folders and different nesting depths, with zero false
positives on the negative controls.

## What worked

- All four expected groups were found, each as exactly one group with the right
  membership — no split groups, no merged groups, no extra members.
- `unique\almost.bin` (same size as the 64 KiB triple, different bytes) was correctly
  **not** grouped. Content hashing is doing the real work; the size pass is only a
  prefilter, as documented.
- Every file in a group carries the same BLAKE3 hash and an absolute path.
- The extension-case variant (`pixel.png` / `pixel-copy.PNG`) grouped correctly, i.e.
  matching is content-based and not extension-based.

## Finding 1 — the default minimum size is 8192 bytes (high impact)

`-m / --minimal-file-size` defaults to `8192`. Re-running the *same* corpus with
default options returned **2 of 4** groups: the 99 B text pair and the 70 B PNG pair
were silently omitted, with exit code 0 and no warning on stderr.

For Dedup this is a correctness trap, not a tuning knob: a user's duplicate
`.txt`, `.ini`, `.json`, `.csv` or small `.png` files will simply not be reported and
the UI will claim "no duplicates". The Go integration must always pass an explicit
`-m 1` (or a user-visible threshold) and must never rely on the default.

## Finding 2 — exit code 11 when duplicates are found (medium impact)

Without `-W`, a scan that finds duplicates exits **11**, not 1 and not 0. With `-W`
(`--ignore-error-code-on-found`) it exits 0.

A Go caller that treats "non-zero exit" as failure will report a successful scan as an
error. Either always pass `-W` and judge success by the presence and validity of the
JSON file, or explicitly whitelist exit code 11 as "completed, duplicates found".
Do not hard-code `1`.

## Finding 3 — the scanned root path is lower-cased in JSON (medium impact)

The `-d` argument is emitted lower-cased; path segments discovered below the root keep
their true case.

```
-d  C:\Dedup-Development\experiments\01-basic-detection\probe-case\UpperDir
out C:\dedup-development\experiments\01-basic-detection\probe-case\upperdir\SubDir\MiXeD-Case-Name.TXT
```

Consequences for Dedup:

- Windows file operations still work (NTFS is case-insensitive), so deletion/quarantine
  by path is safe.
- But the path is **not** a stable identity key. If the DB stores a path from an earlier
  scan and compares it to a later scan, or joins against paths produced by another
  source (Windows API, user input), case differences will cause mismatches on any
  case-sensitive comparison, including Go's `==` on strings.
- Displaying `c:\users\bob\pictures` where the user's folder is `Pictures` looks broken
  in a commercial UI.

Mitigation: canonicalise on ingest (normalise to the true on-disk case via
`GetLongPathName`/`os.Stat`, or store a case-folded key plus the display path from the
filesystem), and never treat the JSON path string as a primary key. Confirmed and
expanded in experiment 07.

## Cost at this scale

15 files / 0.8 MB: 0.16 s wall, 21.6 MB peak RSS, 0.6 MB read. Startup dominates;
this is process overhead, not scanning cost. Real cost curves are in experiment 04 and
experiment 10.

## Residual risks for the product

- Small-file blindness is silent (no warning, exit 0) — must be handled in code.
- Exit-code semantics are unusual — must be handled in code.
- Root-path case loss — must be handled in code.

All three are integration defects, not detection defects. None of them blocks using
Czkawka as the engine, but each one is a bug that would ship if the wrapper is written
naively.
