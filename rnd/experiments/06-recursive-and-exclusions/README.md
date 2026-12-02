# Experiment 06 — Traversal, directory and extension exclusions

The generated 8-file fixture was scanned with recursive and nonrecursive modes, `-e`, `-P`, and wildcard `-E` exclusions. A first revalidation helper accidentally treated uppercase `-P` as lowercase `-p` because PowerShell comparisons are case-insensitive; its first-pass summary is retained and superseded by `revalidation3/`.

Corrected results: recursive scan returned 2 groups/8 files; `-R` returned 1 group/2 files; `-e <excluded_dir>` removed that subtree; `-P tmp` and `-P .tmp` both removed `skip.tmp`; `-E */tmp/*` removed the wildcard target. All commands and raw JSON/stdout/stderr are in `revalidation3/`.
