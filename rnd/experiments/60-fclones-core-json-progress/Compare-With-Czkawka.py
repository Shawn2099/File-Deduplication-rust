import collections
import hashlib
import json
from pathlib import Path

cz_path = Path(r"experiments/59-rust-core-json-progress/runs/full-c-20261130-024608/results.json")
fc_path = Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/results.json")
cz = json.loads(cz_path.read_text(encoding="utf-8"))
fc = json.loads(fc_path.read_text(encoding="utf-8"))

def norm(path: str, fclones: bool = False) -> str:
    if fclones:
        # FClones serializes Windows paths in STFU8; literal backslashes are doubled.
        path = path.replace("\\\\", "\\")
    path = path.replace("/", "\\")
    if path.startswith("\\\\?\\"):
        path = path[4:]
    return path.casefold()

cz_groups = {}
for group in cz["groups"]:
    paths = frozenset(norm(member["path"]) for member in group["members"])
    cz_groups[(group["size_bytes"], paths)] = group
fc_groups = {}
for group in fc["groups"]:
    paths = frozenset(norm(path, True) for path in group["files"])
    fc_groups[(group["file_len"], paths)] = group
cz_keys, fc_keys = set(cz_groups), set(fc_groups)
common = cz_keys & fc_keys
cz_members = {p for _, paths in cz_keys for p in paths}
fc_members = {p for _, paths in fc_keys for p in paths}
cz_size_map = {paths: size for size, paths in cz_keys}
fc_size_map = {paths: size for size, paths in fc_keys}
cz_path_sets, fc_path_sets = set(cz_size_map), set(fc_size_map)
report = {
    "comparison": "exact duplicate group membership (case-insensitive normalized Windows paths plus size)",
    "czkawka": {
        "engine_version": cz.get("engine_version"), "status": cz.get("status"),
        "duration_ms": cz.get("duration_ms"), "groups": len(cz_keys),
        "member_paths_in_duplicate_groups": sum(len(paths) for _, paths in cz_keys),
        "warnings": len(cz.get("warnings", [])), "errors": len(cz.get("errors", [])),
        "summary": cz.get("summary"),
    },
    "fclones": {
        "engine_version": fc.get("header", {}).get("version"),
        "status": next((json.loads(line).get("status") for line in reversed(Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/progress.jsonl").read_text(encoding="utf-8").splitlines()) if json.loads(line).get("event") == "complete"), None),
        "duration_ms": next((json.loads(line).get("elapsed_ms") for line in reversed(Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/progress.jsonl").read_text(encoding="utf-8").splitlines()) if json.loads(line).get("event") == "complete"), None),
        "groups": len(fc_keys), "member_paths_in_duplicate_groups": sum(len(paths) for _, paths in fc_keys),
        "warnings": sum(1 for line in Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/progress.jsonl").read_text(encoding="utf-8").splitlines() if json.loads(line).get("event") == "diagnostic" and json.loads(line).get("level") == "warning"),
        "errors": sum(1 for line in Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/progress.jsonl").read_text(encoding="utf-8").splitlines() if json.loads(line).get("event") == "diagnostic" and json.loads(line).get("level") == "error"),
        "summary": fc.get("header", {}).get("stats"),
    },
    "group_comparison": {
        "exact_groups_shared": len(common),
        "only_czkawka": len(cz_keys - fc_keys), "only_fclones": len(fc_keys - cz_keys),
        "same_path_membership_ignoring_reported_size": len(cz_path_sets & fc_path_sets),
        "path_sets_with_different_reported_size": sum(1 for paths in cz_path_sets & fc_path_sets if cz_size_map[paths] != fc_size_map[paths]),
        "duplicate_member_paths_shared": len(cz_members & fc_members),
        "member_paths_only_czkawka": len(cz_members - fc_members),
        "member_paths_only_fclones": len(fc_members - cz_members),
    },
    "result_sha256": {
        "czkawka": hashlib.sha256(cz_path.read_bytes()).hexdigest(),
        "fclones": hashlib.sha256(fc_path.read_bytes()).hexdigest(),
    },
}
out = Path(r"experiments/60-fclones-core-json-progress/runs/full-c-20261130-094500/comparison-summary.json")
out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
print(json.dumps(report, indent=2, ensure_ascii=False))
print(f"Saved {out}")
