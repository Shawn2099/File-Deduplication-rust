# Czkawka duplicate CLI flag reference

Verified against the installed `engine/czkawka_cli.exe` version **12.0.2** on 2026-11-29. Source evidence: [`logs/duplicate-help-current.txt`](../logs/duplicate-help-current.txt), [`logs/version.txt`](../logs/version.txt), binary SHA-256 `EB7C2009D2DD49CF5202ACBD65370CAECE0A3F819B9515E727CEDB1EC088ED1A` (recorded by experiment 01). “Not stated” means `dup --help` gives no default; it must not be inferred.

## Detection and selection

| Flag | Default | Accepted values / purpose |
|---|---|---|
| `-d, --directories <DIRECTORIES>` | Required | One or more absolute scan roots. Roots are scanned and are not reference roots. |
| `-r, --reference-directories <REFERENCE_DIRECTORIES>` | none | One or more absolute reference roots; matching non-reference files are reported against them. |
| `-s, --search-method <SEARCH_METHOD>` | `HASH` | `NAME`, `SIZE`, `SIZE_NAME`, `HASH`. `HASH` compares whole-file hashes; `SIZE` is explicitly documented as inaccurate. |
| `-t, --hash-type <HASH_TYPE>` | `BLAKE3` | Verified accepted values: `BLAKE3`, `CRC32`, `XXH3`. Invalid `SHA256` returns CLI usage error 2. SHA-256 is used independently in this lab as ground truth, not as a Czkawka hash option. |
| `-m, --minimal-file-size <MINIMAL_FILE_SIZE>` | `8192` bytes | Unsigned byte threshold. `1` is accepted; `0` is rejected by runtime validation. |
| `-i, --maximal-file-size <MAXIMAL_FILE_SIZE>` | `18446744073709551615` bytes | Maximum file size in bytes. Lower values reduce work. |
| `-l, --case-sensitive-name-comparison` | off | Enables case-sensitive name comparison. Relevant to name-based comparisons; hash mode remains content-based. |
| `-L, --allow-hard-links` | off | Treat hard links as separate files; default behavior detects/filters hard links so they count once. Help verified; runtime behavior could not be exercised because link creation was denied. |

## Traversal and file filters

| Flag | Default | Accepted values / purpose |
|---|---|---|
| `-e, --excluded-directories <EXCLUDED_DIRECTORIES>` | none | Absolute directories ignored completely. |
| `-E, --excluded-items <EXCLUDED_ITEMS>` | none | Wildcard items, e.g. `*/temp*`, `*.tmp`; help warns this may be slower than `-e`. Macros: `DEFAULT`, `$TRASH`. |
| `-x, --allowed-extensions <ALLOWED_EXTENSIONS>` | all extensions | Extension list; macros `IMAGE`, `TEXT`, `VIDEO`, `MUSIC`. Help lists their expansions. |
| `-P, --excluded-extensions <EXCLUDED_EXTENSIONS>` | none | Extension list to omit. The help does not specify whether a leading dot is accepted; this lab verified the bare token `tmp`. |
| `-R, --not-recursive` | off (recursive) | Scan only top-level entries of the specified roots. |

## Cache, concurrency, output, process behavior

| Flag | Default | Accepted values / purpose |
|---|---|---|
| `-T, --thread-number <THREAD_NUMBER>` | `0` | Nonnegative integer; `0` uses all available CPU threads, positive values limit scanning threads. Runtime runs at 0, 1, 2, and 8 completed. |
| `-H, --disable-cache` | cache enabled | Disables cache for a fresh scan. Persistent cache path was selected in this lab with `CZKAWKA_CACHE_PATH`; this is an environment setting observed in logs, not a `dup` flag. |
| `-u, --use-prehash-cache` | off | Uses the prehash cache to avoid rehashing already-hashed files. Full cache is separately used by default unless `-H`. |
| `-Z, --minimal-prehash-cache-file-size <...>` | `257144` bytes | Minimum size for prehash cached files. |
| `-c, --minimal-cached-file-size <...>` | `257144` bytes | Minimum size to include in the hash cache; larger values reduce cache size but cause more rehashing. |
| `-f, --file-to-save <file-name>` | no text file | Human-readable formatted results. |
| `-C, --compact-file-to-save <json-file-name>` | no compact JSON | Minified JSON output. |
| `-p, --pretty-file-to-save <pretty-json-file-name>` | no pretty JSON | Indented JSON output. This is the JSON form used in the experiments. |
| `-N, --do-not-print-results` | off | Suppresses result listing on stdout while preserving requested output files. |
| `-M, --do-not-print-messages` | off | Suppresses informational messages, warnings, and errors on console. Use cautiously when diagnosing failures. |
| `-W, --ignore-error-code-on-found` | off | Suppresses the special nonzero exit code when duplicate/similar files are found. Observed duplicate scan exit changes from 11 to 0. |
| `-h, --help` | n/a | Prints `dup` help and exits. |

## Destructive-operation flags (documented only; not used)

| Flag | Default | Purpose |
|---|---|---|
| `-D, --delete-method <DELETE_METHOD>` | `NONE` | `AEN`, `AEO`, `ON`, `OO`, `AEB`, `AES`, `OB`, `OS`, `HARD`, `NONE`. Selects deletion/link behavior. |
| `-Q, --dry-run` | off | Show planned operations without executing. |
| `-y, --move-to-trash` | off | Move selected files to system trash/recycle bin instead of permanent deletion. |

No destructive operation was requested or used. Commands in the evidence use no `-D` other than the harmless documented default `NONE` (implicit).
