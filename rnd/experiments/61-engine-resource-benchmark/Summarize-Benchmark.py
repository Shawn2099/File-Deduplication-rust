import hashlib, json, statistics
from pathlib import Path
base = Path(r"experiments/61-engine-resource-benchmark/run-20261130-20k")
manifest = json.loads((base / "manifest.json").read_text(encoding="utf-8"))
files = [p for p in (base / "corpus").rglob("*") if p.is_file()]
by_rel = {row["relative_path"]: row for row in manifest["files"]}
changed = []
for p in files:
    row = by_rel.get(p.relative_to(base / "corpus").as_posix())
    if row is None or p.stat().st_size != row["size"] or hashlib.sha256(p.read_bytes()).hexdigest() != row["sha256"]:
        changed.append(str(p))

def run(name):
    folder = base / "runs" / name
    summary = json.loads((folder / "summary.json").read_text(encoding="utf-8"))
    samples = [json.loads(line) for line in (folder / "resource-samples.jsonl").read_text(encoding="utf-8").splitlines()]
    summary["io_read_bytes"] = samples[-1]["io_read_bytes"] if samples else None
    summary["io_write_bytes"] = samples[-1]["io_write_bytes"] if samples else None
    return summary

cz_names = ["czkawka", "czkawka-repeat2", "czkawka-repeat3", "czkawka-repeat4"]
fc_names = ["fclones", "fclones-repeat2", "fclones-repeat3", "fclones-repeat4"]
cz = [run(n) for n in cz_names]
fc = [run(n) for n in fc_names]
metrics = ["elapsed_seconds", "process_cpu_seconds", "peak_working_set_bytes", "io_read_bytes", "io_write_bytes"]
def medians(rows):
    return {key: statistics.median(r[key] for r in rows) for key in metrics}
report = {
    "dataset": {"file_count": manifest["file_count"], "file_size_bytes": manifest["file_size_bytes"], "total_bytes": manifest["file_count"] * manifest["file_size_bytes"], "sha256_ground_truth_groups": manifest["expected_duplicate_groups"], "threads": 4, "hash": "BLAKE3", "engine_cache": "disabled"},
    "integrity_after_all_runs": {"files_expected": len(manifest["files"]), "files_found": len(files), "changed_missing_or_extra": len(changed), "passed": len(files) == len(manifest["files"]) and not changed},
    "validation": {"runs_total": len(cz) + len(fc), "runs_matching_sha256_ground_truth": sum(r.get("membership_match", False) for r in cz + fc), "expected_groups_each": 100, "warnings_errors_all_runs": all(r.get("warnings", 0) == 0 and r.get("errors", 0) == 0 for r in cz + fc)},
    "runs": {"czkawka": cz, "fclones": fc},
    "initial_order_sensitive_trial": {"order": ["Czkawka", "FClones"], "czkawka_seconds": cz[0]["elapsed_seconds"], "fclones_seconds": fc[0]["elapsed_seconds"], "interpretation": "First Czkawka walk was much slower than later warm-cache runs; exclude this unequal-cache pair from engine ranking."},
    "warm_repeat_medians": {"czkawka": medians(cz[1:]), "fclones": medians(fc[1:])},
    "limits": ["Only one small-file workload and three warm repeats per engine.", "Sequential runs share the Windows file cache; the initial Czkawka run was an outlier and the first pair is not comparable.", "OS process I/O bytes are not physical disk throughput.", "This benchmark does not cover large files, cold-cache control, different storage devices, or thread scaling."],
}
out = base / "benchmark-summary.json"
out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
print(json.dumps({"integrity": report["integrity_after_all_runs"], "warm_repeat_medians": report["warm_repeat_medians"], "validation": report["validation"], "initial_order_sensitive_trial": report["initial_order_sensitive_trial"], "summary_file": str(out)}, indent=2))
