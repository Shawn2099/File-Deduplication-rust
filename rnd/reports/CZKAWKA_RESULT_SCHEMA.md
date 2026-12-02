# Czkawka `dup` result schema

Inspected and experimentally verified against Czkawka CLI 12.0.2. Primary evidence: experiment 07's [`schema-validation.json`](../experiments/07-json-output-and-metadata/revalidation/schema-validation.json), compact/pretty/human files under its `revalidation/raw/`, and the 200-entry [generated duplicate inventory](../experiments/10-large-scale-stress-test/revalidation2/duplicate-inventory.json).

## JSON structure in `HASH` mode

The top level is an object keyed by file size as a decimal string. Each value is an array of duplicate groups. Each group contains file objects with these Czkawka attributes:

| Attribute | Type / meaning | Verified behavior |
|---|---|---|
| `path` | String; engine-reported path | Absolute in tested output. The scan-root prefix was lowercased; descendants retained case. |
| `modified_date` | Integer; Unix timestamp in seconds | Matched the on-disk `LastWriteTimeUtc` at whole-second precision on the fixture. |
| `size` | Integer; bytes | Matched filesystem file length for all verified items. |
| `hash` | String; selected digest | BLAKE3 was 64 lowercase hex characters and uniform within each `HASH` group. For the non-hash search methods, the emitted `hash` was empty. |

The top-level size key is grouping metadata rather than a per-file attribute. The file objects have no observed creation time, extension, MIME/type, permissions, owner, inode/file ID, link count, volume ID, or content preview. Dedup must obtain any such fields from the filesystem/platform APIs.

## Output forms

- `-p, --pretty-file-to-save`: indented JSON.
- `-C, --compact-file-to-save`: minified JSON. Experiment 07 verified that compact and pretty output parse to the same data and compact output is one line.
- `-f, --file-to-save`: human-readable group sizes and paths; it did not contain full per-file digest values.
- `-N`: suppresses result listings on stdout, while message output can still appear. `-M` suppresses messages, warnings, and errors too; do not use it when those diagnostics are needed.

Non-HASH search modes do not share the exact same outer structure. Experiment 02 observed `SIZE` keyed by size with a list of files, `NAME` keyed by basename, and `SIZE_NAME` as an array. Always parse according to the selected method or, preferably, only consume `HASH` mode for duplicate verification.

## Dedup inventory export

The experiment 10 inventory includes each reported file's four Czkawka values exactly under `czkawka`, alongside experiment-only SHA-256 checks and size/existence checks. It is not a broader claim about attributes Czkawka emits.
