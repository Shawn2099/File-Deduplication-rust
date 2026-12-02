# Dedup V1 engine recommendations

## Accuracy settings

The generated SHA-256 comparisons establish the following choices for duplicate discovery:

- Use `-s HASH` and `-t BLAKE3`. In experiment 02, `SIZE` produced two mixed-content groups, and `NAME`/`SIZE_NAME` each produced a mixed-content group. Only `HASH` found the complete non-empty SHA-256 duplicate set with no false-positive groups. BLAKE3, CRC32, and XXH3 agreed on membership in experiment 11, but BLAKE3 is the installed help's recommended hash and is the selected default here.
- Pass `-m 1`. The installed default is 8192 bytes; experiment 01 returned one of four groups at default but all four with `-m 1`. Boundary tests confirmed an inclusive byte threshold. Empty files are outside the accepted minimum range because `-m 0` is rejected; detect zero-byte duplicates separately if required.
- Use `-T 0` for the first production setting. On 5,000 files, one run each at T=0/1/2/4 took 2.030/2.033/2.251/2.033 seconds, with the same 100 groups. These single trials do not establish a statistically meaningful fastest setting. Let users cap threads later if responsiveness matters.

## Recommended scan command

```text
czkawka_cli.exe dup -d <absolute-root-1> -d <absolute-root-2> -m 1 -s HASH -t BLAKE3 -T 0 -p <unique-result.json> -N -W
```

The repeated `-d` form was verified for multiple roots. Use a unique JSON path for every run. Set child-process `CZKAWKA_CACHE_PATH` to a stable, writable, Dedup-owned cache directory; do not pass `-H` for routine scans. Cache is enabled by default. Do not add `-u` to the default profile yet: with the small generated corpus, five warm-cache scans had a median of 0.169 s versus 0.150 s for five cache-disabled scans. This shows no benefit at that size, not that caching cannot help larger repeated scans. Retain an explicit `-H` fresh-scan diagnostic mode and compare complete result membership when validating caches.

## Result and error handling

1. Capture stdout, stderr, process exit code, engine version, arguments, and scan timestamps. `-N` suppresses result listings, but it does not suppress Czkawka messages; concurrent runs still wrote cache-status messages to stdout. Avoid `-M` in the normal diagnostic path because it suppresses errors and warnings as well as informational messages.
2. Do not treat exit 0 as sufficient proof of success. A missing scan root returned exit 0 and `{}` JSON while stdout contained a critical error. A result path with a missing parent also returned 0, wrote no JSON, and emitted an error. Require all input roots to exist before launch, require the output parent to be created by Dedup, and require process completion plus a parseable, non-stale JSON file.
3. Treat exit 0 as completed only after those checks. Exit 11 was observed for findings without `-W`; `-W` changes that case to 0. Exit 2 was observed for invalid arguments. Other failure codes remain unclassified.
4. Check each emitted path exists and belongs under an approved scan root. Compare the emitted `size` and `modified_date` with filesystem metadata, require at least two distinct paths per group, reject repeated paths, and compare content independently with SHA-256 before showing a group as verified.
5. Store Czkawka's JSON `path` as the engine-reported path and resolve a second display/canonical path from the filesystem. The scan-root prefix is lowercased in results. Do not use this raw string as a durable file identity.
6. Keep the scan/report stage read-only. Omit `-D`, `-Q`, and `-y`; do not request hard-link creation. Dedup V1 should present verified candidates and make no file changes.

## Result fields

The per-file JSON object contains `path`, `modified_date`, `size`, and `hash`. `modified_date` is Unix seconds; `size` is bytes; `hash` is the selected Czkawka digest for `HASH` mode and blank for the non-hash modes tested. The JSON grouping key and structure vary with search method. See [Czkawka result schema](CZKAWKA_RESULT_SCHEMA.md) and the full [generated duplicate inventory](../experiments/10-large-scale-stress-test/revalidation2/duplicate-inventory.json).

## Limits

Evidence is for Czkawka 12.0.2 on this Windows workspace. Three-root scans used one physical C: volume; no independent physical cross-volume run was available. The permission-denied ACL attempt did not actually deny reads. Thread and cache timing trials are small and single-host. Later-stage interrupted JSON, hard links, and symlinks are unverified. See the [experiment index](EXPERIMENT_01_10_INDEX.md).
