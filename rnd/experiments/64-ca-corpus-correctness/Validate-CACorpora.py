from __future__ import annotations
import hashlib, json, ntpath, subprocess, time
from pathlib import Path

BASE=Path(__file__).resolve().parent
RUN=BASE/'run-20261130'
CZ=Path(r'C:\Dedup-Development\experiments\59-rust-core-json-progress\build\release\czkawka-core-json-progress.exe')
FC=Path(r'C:\Dedup-Development\experiments\60-fclones-core-json-progress\target\release\fclones-core-json-progress.exe')
CORPORA={
 'edge-cases':Path(r'C:\Dedup-Development\experiments\13-edge-case-filenames-and-extensions\data'),
 'ca-multinational':Path(r'C:\Dedup-Development\experiments\14-ca-firm-multinational-documents\data'),
}

def norm(path, escaped=False):
 if escaped: path=path.replace('\\\\','\\')
 return ntpath.normcase(ntpath.normpath(path)).casefold()
def sha(path):
 h=hashlib.sha256()
 with path.open('rb') as f:
  for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
 return h.hexdigest()
def inventory(root):
 return {norm(str(p.resolve())):(p.stat().st_size,sha(p)) for p in root.rglob('*') if p.is_file()}
def expected_groups(inv):
 buckets={}
 for path,(size,digest) in inv.items(): buckets.setdefault((size,digest),set()).add(path)
 return {(size,frozenset(paths)) for (size,_),paths in buckets.items() if len(paths)>1}
def compare(engine,data):
 if engine=='czkawka':
  groups={(int(g['size_bytes']),frozenset(norm(m['path']) for m in g['members'])) for g in data['groups']}
 else:
  groups={(int(g['file_len']),frozenset(norm(p,True) for p in g['files'])) for g in data['groups']}
 return groups

def main():
 if RUN.exists(): raise RuntimeError(f'Refusing to overwrite {RUN}')
 RUN.mkdir(parents=True)
 report={'runs':[],'corpus_audit':{}}
 manifests={}
 for name,root in CORPORA.items():
  inv=inventory(root); expected=expected_groups(inv); manifests[name]=inv
  report['corpus_audit'][name]={'root':str(root),'files':len(inv),'bytes':sum(v[0] for v in inv.values()),'expected_duplicate_groups':len(expected),'expected_duplicate_members':sum(len(paths) for _,paths in expected),'extension_counts':{ext:sum(Path(p).suffix.casefold()==ext for p in inv) for ext in sorted({Path(p).suffix.casefold() for p in inv})},'max_absolute_path_chars':max(map(len,inv),default=0),'unicode_paths':sum(any(ord(c)>127 for c in p) for p in inv)}
  (RUN/f'{name}-sha256-manifest.json').write_text(json.dumps([{'path':p,'size':size,'sha256':dig} for p,(size,dig) in sorted(inv.items())],indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
  for engine,exe in [('czkawka',CZ),('fclones',FC)]:
   out=RUN/name/engine; out.mkdir(parents=True)
   if engine=='czkawka': cmd=[str(exe),'--root',str(root),'--output-dir',str(out),'--threads','4']
   else: cmd=[str(exe),str(root),'--root',str(root),'--output-dir',str(out),'--threads','4','--hash-fn','blake3','--min','0','--hidden','--no-ignore','--match-links']
   start=time.perf_counter()
   with (out/'stdout.txt').open('wb') as so,(out/'stderr.txt').open('wb') as se:
    proc=subprocess.Popen(cmd,cwd=BASE,stdout=so,stderr=se); code=proc.wait()
   elapsed=time.perf_counter()-start
   result=out/'results.json'; data=json.loads(result.read_text(encoding='utf-8')); actual=compare(engine,data)
   warnings=len(data.get('warnings',[])) if engine=='czkawka' else sum(json.loads(x).get('event')=='diagnostic' and json.loads(x).get('level')=='warning' for x in (out/'progress.jsonl').read_text(encoding='utf-8').splitlines())
   errors=len(data.get('errors',[])) if engine=='czkawka' else sum(json.loads(x).get('event')=='diagnostic' and json.loads(x).get('level')=='error' for x in (out/'progress.jsonl').read_text(encoding='utf-8').splitlines())
   current=inventory(root); unchanged=current==inv
   expected=expected_groups(inv)
   summary={'corpus':name,'engine':engine,'exit_code':code,'elapsed_seconds':round(elapsed,3),'files_expected':len(inv),'duplicate_groups_expected':len(expected),'duplicate_groups_actual':len(actual),'membership_match':actual==expected,'missing_groups':len(expected-actual),'extra_groups':len(actual-expected),'warnings':warnings,'errors':errors,'corpus_unchanged':unchanged,'result_bytes':result.stat().st_size,'result_sha256':sha(result)}
   (out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n',encoding='utf-8'); report['runs'].append(summary)
 report['all_runs_passed']=all(r['exit_code']==0 and r['membership_match'] and r['corpus_unchanged'] for r in report['runs'])
 (RUN/'audit-summary.json').write_text(json.dumps(report,indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
 print(json.dumps(report,indent=2,ensure_ascii=True))
 if not report['all_runs_passed']: raise RuntimeError('At least one generated corpus run did not match the SHA-256 ground truth.')
if __name__=='__main__':main()
