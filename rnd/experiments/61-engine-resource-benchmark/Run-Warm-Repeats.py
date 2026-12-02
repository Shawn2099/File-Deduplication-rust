import importlib.util, json
from pathlib import Path
base = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location('bench', base / 'Run-Benchmark.py')
bench = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bench)
bench.manifest = json.loads((bench.RUN / 'manifest.json').read_text(encoding='utf-8'))['files']
corpus = bench.CORPUS

def commands(tag):
    f_out = bench.RUNS / f'fclones-{tag}'
    c_out = bench.RUNS / f'czkawka-{tag}'
    f = [str(bench.FC_BIN), str(corpus), '--root', str(corpus), '--output-dir', str(f_out), '--threads', '4', '--hash-fn', 'blake3', '--min', '0', '--hidden', '--no-ignore', '--match-links']
    c = [str(bench.CZ_BIN), '--root', str(corpus), '--output-dir', str(c_out), '--threads', '4']
    return f, c
results=[]
f,c=commands('repeat3')
results.append(bench.run_one('czkawka-repeat3', c, bench.manifest))
results.append(bench.run_one('fclones-repeat3', f, bench.manifest))
f,c=commands('repeat4')
results.append(bench.run_one('fclones-repeat4', f, bench.manifest))
results.append(bench.run_one('czkawka-repeat4', c, bench.manifest))
print(json.dumps(results, indent=2))
