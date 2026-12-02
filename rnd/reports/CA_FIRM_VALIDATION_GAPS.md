# CA-firm corpus correctness and coverage audit

## Scope

All scans used generated experiment folders only. Czkawka and FClones wrappers ran separately with BLAKE3, four threads, and minimum size zero. A Python SHA-256 manifest independently defined exact `(size, content digest)` groups. Both result sets were compared by full path membership, size, and group cardinality. Inputs were inventoried and rehashed after every scan.

## Correctness checks completed

| Generated corpus | Files / bytes | SHA-256 duplicate groups | Czkawka | FClones | Input integrity |
|---|---:|---:|---|---|---|
| Edge-case names and extensions (experiment 13 folder) | 121 / 290,254 B | 15 groups, 40 members | Exact match, exit 0, no warnings | Exact match, exit 0, no warnings | Unchanged |
| CA multinational documents (experiment 14 folder) | 3,445 / 1,719,787 B | 4 groups, 25 members | Exact match, exit 0, no warnings | Exact match, exit 0, no warnings | Unchanged |

The edge-case corpus includes a duplicate whose deepest absolute path is 726 characters, and both engines returned the exact expected path membership. It also includes two accented/Greek filename paths. The CA corpus's longest absolute path is 204 characters and contains no non-ASCII paths.

The CA duplicate groups are five synthetic engagement-letter template files, eight audit-checklist files, six archive-placeholder files, and six copies of a scanned-image byte fixture. This verifies renamed/cross-folder exact copies and empty-file/long-path behavior elsewhere in the edge corpus.

A separate generated CA-style follow-up in `experiments/65-ca-multilingual-deep-paths/run-20261130/` exercises Hindi, Tamil, Arabic and Chinese client/path names, UTF-8 text, 562-character absolute paths, empty pairs, repeated temp/backup files, cross-extension repeats, and same-size/different-content controls. Both engines matched all five SHA-256 groups (12 members), returned exit 0 without warnings, and left all 16 files unchanged.

Machine-readable results, manifests, and raw engine output are in `experiments/64-ca-corpus-correctness/run-20261130/`.

## CA-like structure already represented

The CA corpus has 3,445 files, nine jurisdictions, 100 document labels, and nested client/year/department folders covering GST, income tax, TDS, audit, accounting, payroll, bank, KYC, and compliance. Extensions include PDF, XLSX, DOCX, CSV, XML, TXT, JPG, and ZIP.

## Important realism gaps

- The CA corpus is synthetic text written under document-looking extensions. PDFs, XLSX/DOCX files, and ZIP bundles are placeholders, not structurally valid office documents or archives. The duplicate engine compares bytes, so this validates exact-byte grouping and path handling, not opening or parsing these formats.
- The original CA multinational corpus's filenames and content are ASCII/English only. The follow-up covers multilingual path labels and generated UTF-8 text, but it does not test OCR, language-aware parsing, or locale-specific behavior; exact-duplicate detection should compare bytes only.
- The original CA corpus's longest path is 204 characters. A 562-character CA-shaped path passed in the follow-up, and a 726-character generated path passed in the generic edge corpus.
- No ACL-restricted or locked client file is present in these corpora. Experiment 09's generated deny ACL failed to block reads in its process context, so true access-denied traversal remains unverified. The dedicated standard/elevated ACL harness (36) and locked-file harness (38) are prepared but unrun.
- Hard links, symbolic links, and junction traversal are not covered by these CA corpora. Earlier link creation lacked privileges; the generated link harness (29) remains unrun.
- SMB client access/authentication remains unverified. The existing positive control scanned a Server 2016 host's own share, not a workstation-authenticated client share.
- Common CA artifacts such as valid accounting-software backups, Excel workbooks with real ZIP/XML package structures, scanned valid PDFs/images, email attachments, temporary/lock files from office applications, and renamed near-duplicate revisions need dedicated fixtures. Exact duplicate detection must group byte-identical copies; content that changed, even by one byte, must remain separate.

## Suggested next generated-only cases

1. Add structurally valid generated PDF, XLSX/DOCX, ZIP, CSV/XML, and accounting-backup fixtures; include byte-identical copies, renamed copies, and same-size one-byte-different controls.
2. Run standard-token vs elevated ACL and locked-file probes using the prepared generated-only harnesses when the suite gate is complete and the required token is available.
3. Run generated hard-link/junction/symlink and authenticated SMB client probes when capabilities and the suite gate permit; record unavailable cases as skips, never infer a pass.

These scans are ad hoc corpus validations; they do not substitute for or close the formal experiment-suite harnesses.
