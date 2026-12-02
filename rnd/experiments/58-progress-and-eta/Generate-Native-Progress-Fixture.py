"""Create a deterministic, generated-only dataset for native progress testing."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path


BASE = Path(__file__).resolve().parent / "generated-data" / "native-progress"
DUPLICATE_GROUPS = 1_000
UNIQUE_FILES = 1_000
FILE_BYTES = 4_096


def payload(label: str) -> bytes:
    seed = hashlib.sha256(label.encode("utf-8")).digest()
    return (seed * ((FILE_BYTES // len(seed)) + 1))[:FILE_BYTES]


def main() -> None:
    if BASE.exists():
        raise SystemExit(f"Refusing to overwrite existing generated fixture: {BASE}")
    left = BASE / "copies-a"
    right = BASE / "copies-b"
    unique = BASE / "unique"
    for directory in (left, right, unique):
        directory.mkdir(parents=True)

    for index in range(DUPLICATE_GROUPS):
        data = payload(f"duplicate-group-{index}")
        name = f"duplicate-{index:04d}.bin"
        (left / name).write_bytes(data)
        (right / name).write_bytes(data)

    for index in range(UNIQUE_FILES):
        (unique / f"unique-{index:04d}.bin").write_bytes(payload(f"unique-file-{index}"))

    manifest = {
        "generated_only": True,
        "duplicate_groups_expected": DUPLICATE_GROUPS,
        "members_per_duplicate_group": 2,
        "unique_files_expected": UNIQUE_FILES,
        "bytes_per_file": FILE_BYTES,
        "fixture_bytes": (2 * DUPLICATE_GROUPS + UNIQUE_FILES) * FILE_BYTES,
    }
    (BASE / "fixture-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"fixture": str(BASE), **manifest}, separators=(",", ":")))


if __name__ == "__main__":
    main()
