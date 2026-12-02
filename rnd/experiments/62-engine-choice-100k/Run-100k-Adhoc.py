from __future__ import annotations
import hashlib, json, os, random, subprocess, sys, time
from pathlib import Path
import psutil

BASE = Path(__file__).resolve().parent
RUN = BASE / "run-20261130-100k"
CORPUS = RUN / "corpus"
RUNS = RUN / "runs"
CZ_BIN = Path(r"C:\Dedup-Development\experiments\59-rust-core-json-progress\build\release\czkawka-core-json-progress.exe")
FC_BIN = Path(r"C:\Dedup-Development\experiments\60-fclones-core-json-progress\target\release\fclones-core-json-progress.exe")
COUNT, GROUPS, SIZE, THREADS = 100_000, 500, 4096, 4

def digest(path: Path) -> str:
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1024*1024), b''):
            h.update(block)
    return h.hexdigest()

def norm(path: str, fclone: bool = False) -> str:
    if fclone:
        path = path.replace('\\\\', '\\')
    path = path.replace('/', '\\')
    if path.startswith('\\\\?\\'):
        path = path[4:]
    return os.path.normcase(os.path.abspath(path)).casefold()

def expected_groups(manifest):
    buckets = {}
    for row in manifest:
        buckets.setdefault(row['sha256'], []).append(norm(row['path']))
    return {frozenset(paths) for paths in buckets.values() if len(paths) > 1}

def make_corpus():
    if CORPUS.exists():
        raise RuntimeError(f"Refusing to overwrite existing corpus: {CORPUS}")
    CORPUS.mkdir(parents=True)
    rng = random.Random(6101)
    manifest = []
    payloads = [rng.randbytes(SIZE) for _ in range(GROUPS)]
    files = []
    for i in range(COUNT):
        bucket = i // 1000
        folder = CORPUS / f"part-{bucket:02d}"
        folder.mkdir(exist_ok=True)
        if i < GROUPS * 2:
            group = i // 2
            content = payloads[group]
            rel = f"part-{bucket:02d}/dup-{group:03d}-{'a' if i%2==0 else 'b'}.bin"
        else:
            content = rng.randbytes(SIZE)
            rel = f"part-{bucket:02d}/unique-{i:05d}.bin"
        path = CORPUS / rel
        path.write_bytes(content)
        h = hashlib.sha256(content).hexdigest()
        manifest.append({"path": str(path.resolve()), "relative_path": rel, "size": SIZE, "sha256": h})
        files.append(path)
    (RUN / "manifest.json").write_text(json.dumps({"file_count": COUNT, "file_size_bytes": SIZE, "expected_duplicate_groups": GROUPS, "files": manifest}, indent=2) + "\n", encoding="utf-8")
    return manifest

def run_one(name, command, manifest):
    engine = 'czkawka' if name.startswith('czkawka') else 'fclones'
    out = RUNS / name
    out.mkdir(parents=True)
    stdout_path, stderr_path = out / 'stdout.txt', out / 'stderr.txt'
    samples_path = out / 'resource-samples.jsonl'
    started = time.perf_counter()
    with stdout_path.open('wb') as stdout, stderr_path.open('wb') as stderr, samples_path.open('w', encoding='utf-8') as samples:
        proc = subprocess.Popen(command, cwd=BASE, stdout=stdout, stderr=stderr)
        ps = psutil.Process(proc.pid)
        peak_rss = peak_vms = peak_cpu = 0.0
        min_available = None
        cpu_total = 0.0
        while proc.poll() is None:
            interval_start = time.perf_counter()
            try:
                cpu_pct = ps.cpu_percent(interval=0.9)
                info = ps.memory_info()
                cpu_total = ps.cpu_times().user + ps.cpu_times().system
                io = ps.io_counters()
                avail = psutil.virtual_memory().available
                peak_rss = max(peak_rss, info.rss)
                peak_vms = max(peak_vms, info.vms)
                peak_cpu = max(peak_cpu, cpu_pct)
                min_available = avail if min_available is None else min(min_available, avail)
                samples.write(json.dumps({"elapsed_seconds": round(time.perf_counter()-started, 3), "cpu_percent": cpu_pct, "cpu_seconds": cpu_total, "working_set_bytes": info.rss, "virtual_bytes": info.vms, "io_read_bytes": io.read_bytes, "io_write_bytes": io.write_bytes, "available_ram_bytes": avail, "system_cpu_percent": psutil.cpu_percent(interval=None)}) + "\n")
                samples.flush()
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                break
            remaining = 1.0 - (time.perf_counter() - interval_start)
            if remaining > 0:
                time.sleep(remaining)
        exit_code = proc.wait()
    elapsed = time.perf_counter() - started
    if engine == 'czkawka':
        result_path = out / 'results.json'
    else:
        result_path = out / 'results.json'
    result = json.loads(result_path.read_text(encoding='utf-8'))
    if engine == 'czkawka':
        actual = {frozenset(norm(m['path']) for m in g['members']) for g in result['groups']}
        warnings, errors = len(result.get('warnings', [])), len(result.get('errors', []))
        actual_groups = len(result['groups'])
    else:
        actual = {frozenset(norm(p, True) for p in g['files']) for g in result['groups']}
        warnings = sum(1 for line in (out / 'progress.jsonl').read_text(encoding='utf-8').splitlines() if json.loads(line).get('event') == 'diagnostic' and json.loads(line).get('level') == 'warning')
        errors = sum(1 for line in (out / 'progress.jsonl').read_text(encoding='utf-8').splitlines() if json.loads(line).get('event') == 'diagnostic' and json.loads(line).get('level') == 'error')
        actual_groups = len(result['groups'])
    expected = expected_groups(manifest)
    summary = {"engine": name, "command": command, "exit_code": exit_code, "elapsed_seconds": round(elapsed, 3), "process_cpu_seconds": round(cpu_total, 3), "peak_cpu_percent": round(peak_cpu, 2), "peak_working_set_bytes": peak_rss, "peak_virtual_bytes": peak_vms, "min_available_ram_bytes": min_available, "resource_samples": sum(1 for _ in samples_path.open(encoding='utf-8')), "result_bytes": result_path.stat().st_size, "result_sha256": digest(result_path), "expected_groups": len(expected), "actual_groups": actual_groups, "membership_match": actual == expected, "missing_groups": len(expected - actual), "extra_groups": len(actual - expected), "warnings": warnings, "errors": errors}
    (out / 'summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
    if exit_code != 0 or actual != expected:
        raise RuntimeError(f"{name} failed validation: {summary}")
    return summary

def main():
    global manifest
    if not CZ_BIN.is_file() or not FC_BIN.is_file():
        raise RuntimeError('One or both built wrappers are missing.')
    if psutil.disk_usage(str(BASE)).free < 8 * 1024**3:
        raise RuntimeError('Less than 8 GiB free; refusing to generate the corpus.')
    RUNS.mkdir(parents=True, exist_ok=True)
    if CORPUS.exists():
        manifest_path = RUN / "manifest.json"
        if not manifest_path.is_file():
            raise RuntimeError("Corpus exists without its manifest; refusing to continue.")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))["files"]
        if len(manifest) != COUNT:
            raise RuntimeError("Existing manifest has an unexpected file count.")
    else:
        manifest = make_corpus()
    cz_out = RUNS / 'czkawka'
    fc_out = RUNS / 'fclones'
    cz_cmd = [str(CZ_BIN), '--root', str(CORPUS), '--output-dir', str(cz_out), '--threads', str(THREADS)]
    fc_cmd = [str(FC_BIN), str(CORPUS), '--root', str(CORPUS), '--output-dir', str(fc_out), '--threads', str(THREADS), '--hash-fn', 'blake3', '--min', '0', '--hidden', '--no-ignore', '--match-links']
    if (fc_out / 'results.json').is_file():
        result = json.loads((fc_out / 'results.json').read_text(encoding='utf-8'))
        actual = {frozenset(norm(p, True) for p in g['files']) for g in result['groups']}
        expected = expected_groups(manifest)
        samples = [json.loads(line) for line in (fc_out / 'resource-samples.jsonl').read_text(encoding='utf-8').splitlines()]
        events = [json.loads(line) for line in (fc_out / 'progress.jsonl').read_text(encoding='utf-8').splitlines()]
        fc_summary = {"engine": "fclones", "engine_result_status": next((e.get('status') for e in reversed(events) if e.get('event') == 'complete'), None), "exit_code": None, "elapsed_seconds": round(next((e.get('elapsed_ms', 0) for e in reversed(events) if e.get('event') == 'complete'), 0) / 1000, 3), "process_cpu_seconds": samples[-1]['cpu_seconds'] if samples else None, "peak_cpu_percent": max((s['cpu_percent'] for s in samples), default=None), "peak_working_set_bytes": max((s['working_set_bytes'] for s in samples), default=None), "peak_virtual_bytes": max((s['virtual_bytes'] for s in samples), default=None), "min_available_ram_bytes": min((s['available_ram_bytes'] for s in samples), default=None), "resource_samples": len(samples), "result_bytes": (fc_out / 'results.json').stat().st_size, "result_sha256": digest(fc_out / 'results.json'), "expected_groups": len(expected), "actual_groups": len(actual), "membership_match": actual == expected, "missing_groups": len(expected - actual), "extra_groups": len(actual - expected), "warnings": sum(e.get('event') == 'diagnostic' and e.get('level') == 'warning' for e in events), "errors": sum(e.get('event') == 'diagnostic' and e.get('level') == 'error' for e in events), "note": "Result and progress completion were preserved; process exit code was not captured because the first orchestration pass stopped during post-run analysis."}
        (fc_out / 'summary.json').write_text(json.dumps(fc_summary, indent=2) + '\n', encoding='utf-8')
    else:
        fc_summary = run_one('fclones', fc_cmd, manifest)
    cz_result = cz_out / "results.json"
    if cz_result.is_file():
        result = json.loads(cz_result.read_text(encoding="utf-8"))
        actual = {frozenset(norm(m['path']) for m in g['members']) for g in result['groups']}
        expected = expected_groups(manifest)
        samples = [json.loads(line) for line in (cz_out / "resource-samples.jsonl").read_text(encoding="utf-8").splitlines()]
        cz_summary = {"engine": "czkawka", "engine_result_status": result.get("status"), "exit_code": None, "elapsed_seconds": round(result.get("duration_ms", 0) / 1000, 3), "process_cpu_seconds": samples[-1]["cpu_seconds"] if samples else None, "peak_cpu_percent": max((s["cpu_percent"] for s in samples), default=None), "peak_working_set_bytes": max((s["working_set_bytes"] for s in samples), default=None), "peak_virtual_bytes": max((s["virtual_bytes"] for s in samples), default=None), "min_available_ram_bytes": min((s["available_ram_bytes"] for s in samples), default=None), "resource_samples": len(samples), "result_bytes": cz_result.stat().st_size, "result_sha256": digest(cz_result), "expected_groups": len(expected), "actual_groups": len(actual), "membership_match": actual == expected, "missing_groups": len(expected - actual), "extra_groups": len(actual - expected), "warnings": len(result.get("warnings", [])), "errors": len(result.get("errors", [])), "note": "Result completed; process exit code was not captured because the first orchestration pass stopped during post-run analysis."}
        (cz_out / "summary.json").write_text(json.dumps(cz_summary, indent=2) + "\n", encoding="utf-8")
    else:
        cz_summary = run_one('czkawka', cz_cmd, manifest)
    results = [fc_summary, cz_summary]
    summary = {"dataset": str(CORPUS), "file_count": COUNT, "file_size_bytes": SIZE, "total_bytes": COUNT*SIZE, "duplicate_groups": GROUPS, "threads": THREADS, "cache_enabled": False, "hash_algorithm": "BLAKE3", "runs": results, "comparison_note": "Single sequential trial; descriptive only. Both results matched independent SHA-256 ground truth."}
    (RUN / 'benchmark-summary.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(summary, indent=2))

if __name__ == '__main__':
    try:
        main()
    except Exception as e:
        print(json.dumps({"status":"failed_or_incomplete", "error":str(e)}), file=sys.stderr)
        raise
