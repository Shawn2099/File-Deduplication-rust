# Experiment 34 — SMB share scanning on Windows Server 2016

## Question

Can the validated Czkawka CLI scan a Windows Server 2016 SMB share through a UNC path and identify exact duplicates without modifying source files?

## Environment and scope

- Host: `innovizta-server`, Microsoft Windows Server 2016 Standard, version `10.0.14393`.
- SMB share: `\\10.10.153.208\aam_test`, published on the server as `C:\lan_dest_test`, described by the server as `AAM chaos NAS target`.
- The host was accessed using the existing SSH alias `innoviztawinserver2016`.
- Engine: the workspace's Czkawka CLI 12.0.2 binary. Its known SHA-256 from the existing CLI evidence is `EB7C2009D2DD49CF5202ACBD65370CAECE0A3F819B9515E727CEDB1EC088ED1A`.
- No destructive Czkawka flags were supplied. Scan JSON was staged in Windows Temp and copied back to this workspace.
- Czkawka printed `Properly saved to file 2 cache entries.` The scan used default cache behavior. The narrow follow-up audit found the one-byte `cache_duplicates_Blake3_120.bin` in `C:\Users\Administrator\AppData\Local\Qarmin\Czkawka\cache`, timestamped 2026-11-29 19:17:17. After checking its exact name and size, that cache file was removed. The adjacent `czkawka_cli.log` was left untouched.

## Procedure and result

1. Read the remote OS identity, published SMB share list and test-share directory listing over SSH.
2. Ran the scanner against the existing `CHAOS_SUITE\FY25-26` subtree and the `aam_test` root using server-local paths. Both produced `{}`. These are empty-result observations, not positive detection evidence.
3. Confirmed the server could list `\\10.10.153.208\aam_test\CHAOS_SUITE\FY25-26` through SMB UNC.
4. Created a unique generated fixture folder `C:\lan_dest_test\DedupValidation_Codex_20261129_1918` with `A\copy-a.bin` and `B\copy-b.bin`, each 65,536 zero bytes. This was an isolated folder under the explicitly labeled test share.
5. Ran `dup` with `-m 1 -s HASH -t BLAKE3 -T 2 -p <unique-json> -N -W` against the fixture's SMB UNC path.
6. Czkawka returned one group containing exactly the two expected paths, each with size 65,536 and the same BLAKE3 digest. Independent server-side SHA-256 for both files was `DE2F256064A0AF797747C2B97505DC0B9F3DF0DE4F489EAC731C23AE9CA9CC31`.
7. Removed only the generated fixture folder, uploaded scanner copy, and temporary JSON files after checking the expected generated fixture files existed. Remote post-cleanup checks reported `fixture_exists=false`, `scanner_exists=false`, and `result_exists=false`.

The positive-control result is preserved in [`raw/server2016-smb-positive.json`](raw/server2016-smb-positive.json). Empty-result JSON from the earlier server-local scans is preserved alongside it. Captured combined SSH output notes are in [`raw/server-session-observations.txt`](raw/server-session-observations.txt); remote stdout and stderr were not separately redirected. Commands and structured outcomes are in [`commands.txt`](commands.txt) and [`metrics.json`](metrics.json).

## Limits

- This proves that Czkawka 12.0.2 running on this Server 2016 host can traverse its own published SMB share through a UNC path and find a generated cross-directory duplicate pair.
- It does **not** prove a separate workstation can authenticate to and scan the share. A local workstation Czkawka attempt against the UNC path reported that the path did not exist; this environment did not establish workstation SMB access. SSH access and SMB access are distinct.
- The existing share scan returned no groups; its full file count and complete ground-truth manifest were not collected.
- This is one Server 2016 host and one small fixture, not broad NAS, permissions, disconnect, latency, large-file, or concurrent-client validation.
- No original source files were modified or deleted. The generated fixture, temporary remote scanner/output files, and the exact one-byte Czkawka cache file were cleaned up. The adjacent Czkawka log remains; the cache folder was not inventoried before the scan, so its pre-scan state is unknown.

## Conclusion

**Positive for server-side SMB UNC traversal and exact duplicate grouping on Server 2016.** Workstation-to-NAS SMB access remains unverified and needs a separate credentialed client test. Keep Phase 4 Experiment 34 open for that client-side case and for broader network-share error handling.

## Cache audit note

An initial attempt to recursively enumerate the Administrator profile for Czkawka cache files was rejected by automatic review because it would inspect an unrelated, potentially private application profile. After the user's approval, a narrow direct-child names/sizes/timestamps check located the exact cache file; only that named one-byte engine cache file was removed. The adjacent log and other profile files were left untouched. Future server scans should use the verified `-H` option or an explicitly isolated cache path.
