import importlib.util, json
from pathlib import Path
base = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('bench', base / 'Run-Benchmark.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)
bench.manifest = json.loads((bench.RUN / 'manifest.json').read_text(encoding='utf-8'))['files']
corpus = bench.CORPUS
fc_out = bench.RUNS / 'fclones-repeat2'
cz_out = bench.RUNS / 'czkawka-repeat2'
fc_cmd = [str(bench.FC_BIN), str(corpus), '--root', str(corpus), '--output-dir', str(fc_out), '--threads', str(bench.THREADS), '--hash-fn', 'blake3', '--min', '0', '--hidden', '--no-ignore', '--match-links']
cz_cmd = [str(bench.CZ_BIN), '--root', str(corpus), '--output-dir', str(cz_out), '--threads', str(bench.THREADS)]
results = [bench.run_one('fclones-repeat2', fc_cmd, bench.manifest), bench.run_one('czkawka-repeat2', cz_cmd, bench.manifest)]
print(json.dumps(results, indent=2))
