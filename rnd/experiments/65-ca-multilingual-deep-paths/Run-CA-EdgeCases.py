import hashlib, json, ntpath, subprocess, time
from pathlib import Path

BASE=Path(__file__).resolve().parent
RUN=BASE/'run-20261130'
CORPUS=RUN/'corpus'
CZ=Path(r'C:\Dedup-Development\experiments\59-rust-core-json-progress\build\release\czkawka-core-json-progress.exe')
FC=Path(r'C:\Dedup-Development\experiments\60-fclones-core-json-progress\target\release\fclones-core-json-progress.exe')

def norm(p,escaped=False):
 if escaped:p=p.replace('\\\\','\\')
 return ntpath.normcase(ntpath.normpath(p)).casefold()
def sha(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1024*1024),b''):h.update(b)
 return h.hexdigest()
def inventory():
 return {norm(str(p.resolve())):(p.stat().st_size,sha(p)) for p in CORPUS.rglob('*') if p.is_file()}
def groups(inv):
 b={}
 for p,(s,h) in inv.items():b.setdefault((s,h),set()).add(p)
 return {(s,frozenset(ps)) for (s,h),ps in b.items() if len(ps)>1}
def main():
 if RUN.exists():raise RuntimeError(f'Refusing to overwrite {RUN}')
 CORPUS.mkdir(parents=True)
 files={
  'India/ग्राहक-शक्ति/FY2025-26/GST/रिटर्न-v1.pdf':'Synthetic CA duplicate — GST summary — वित्तीय वर्ष 2025-26\n',
  'Tamil/தமிழ்-வாடிக்கையாளர்/FY2025-26/GST/திரும்ப-v1.pdf':'Synthetic CA duplicate — GST summary — वित्तीय वर्ष 2025-26\n',
  'Arabic/شركة-النور/FY2025-26/GST/إقرار-v1.pdf':'Synthetic CA duplicate — GST summary — वित्तीय वर्ष 2025-26\n',
  'Chinese/中文客户/FY2025-26/审计/报告-v1.pdf':'Synthetic CA duplicate — GST summary — वित्तीय वर्ष 2025-26\n',
  'WorkingPapers/Trial-Balance.xlsx':'Synthetic exact backup of a working-paper fixture.\n',
  'WorkingPapers/Trial-Balance.xlsx.bak':'Synthetic exact backup of a working-paper fixture.\n',
  'Temp/return.tmp':'Synthetic temporary return bytes, same exact copy.\n',
  'Temp/return-final.bak':'Synthetic temporary return bytes, same exact copy.\n',
  'Negative/same-size-a.bin':'AAAA-SAME-SIZE-CONTROL',
  'Negative/same-size-b.bin':'BBBB-SAME-SIZE-CONTROL',
  'Language/हिन्दी.txt':'कर रिटर्न विवरण\n',
  'Language/தமிழ்.txt':'வரி வருமான விவரம்\n',
  'Empty/a.pdf':'',
  'Empty/b.pdf':'',
 }
 for rel,content in files.items():
  p=CORPUS/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(content.encode('utf-8'))
 deep=CORPUS/'India'/'ABC-Industries'/'FY2025-26'/'GST'/'Working-Papers'/'Final'/'Client-Approved'/'Archive'
 for i in range(5):deep=deep/('department-segment-%02d-'%i+('x'*38))
 deep.mkdir(parents=True)
 deep_file=deep/(('GST-reconciliation-'+'y'*70)+'.xlsx')
 deep_file.write_bytes(b'SYNTHETIC DEEP PATH DUPLICATE\n' * 32)
 (CORPUS/'India'/'ABC-Industries'/'FY2025-26'/'GST'/'reconciliation-copy.xlsx').write_bytes(deep_file.read_bytes())
 inv=inventory(); expected=groups(inv)
 (RUN/'sha256-manifest.json').write_text(json.dumps([{'path':p,'size':s,'sha256':h} for p,(s,h) in sorted(inv.items())],indent=2,ensure_ascii=False)+'\n',encoding='utf-8')
 runs=[]
 for engine,exe in [('czkawka',CZ),('fclones',FC)]:
  out=RUNS/engine if False else RUN/'runs'/engine;out.mkdir(parents=True)
  if engine=='czkawka':cmd=[str(exe),'--root',str(CORPUS),'--output-dir',str(out),'--threads','4']
  else:cmd=[str(exe),str(CORPUS),'--root',str(CORPUS),'--output-dir',str(out),'--threads','4','--hash-fn','blake3','--min','0','--hidden','--no-ignore','--match-links']
  t=time.perf_counter()
  with (out/'stdout.txt').open('wb') as so,(out/'stderr.txt').open('wb') as se:proc=subprocess.Popen(cmd,cwd=BASE,stdout=so,stderr=se);code=proc.wait()
  elapsed=time.perf_counter()-t;result=out/'results.json';data=json.loads(result.read_text(encoding='utf-8'))
  if engine=='czkawka':actual={(int(g['size_bytes']),frozenset(norm(m['path']) for m in g['members'])) for g in data['groups']};warn=len(data.get('warnings',[]));err=len(data.get('errors',[]))
  else:
   actual={(int(g['file_len']),frozenset(norm(p,True) for p in g['files'])) for g in data['groups']};ev=[json.loads(x) for x in (out/'progress.jsonl').read_text(encoding='utf-8').splitlines()];warn=sum(x.get('event')=='diagnostic' and x.get('level')=='warning' for x in ev);err=sum(x.get('event')=='diagnostic' and x.get('level')=='error' for x in ev)
  unchanged=inventory()==inv
  s={'engine':engine,'exit_code':code,'elapsed_seconds':round(elapsed,3),'files':len(inv),'max_absolute_path_chars':max(map(len,inv)),'unicode_path_count':sum(any(ord(c)>127 for c in p) for p in inv),'expected_groups':len(expected),'expected_members':sum(len(p) for _,p in expected),'actual_groups':len(actual),'membership_match':actual==expected,'missing_groups':len(expected-actual),'extra_groups':len(actual-expected),'warnings':warn,'errors':err,'corpus_unchanged':unchanged,'result_bytes':result.stat().st_size,'result_sha256':sha(result)}
  (out/'summary.json').write_text(json.dumps(s,indent=2)+'\n',encoding='utf-8');runs.append(s)
 report={'fixture':'generated CA-style multilingual and nested-path corpus','inputs':{'file_count':len(inv),'sha256_ground_truth_groups':len(expected),'max_absolute_path_chars':max(map(len,inv)),'unicode_path_count':sum(any(ord(c)>127 for c in p) for p in inv)},'runs':runs,'all_passed':all(x['exit_code']==0 and x['membership_match'] and x['corpus_unchanged'] for x in runs)}
 (RUN/'summary.json').write_text(json.dumps(report,indent=2,ensure_ascii=False)+'\n',encoding='utf-8');print(json.dumps(report,indent=2,ensure_ascii=True))
 if not report['all_passed']:raise RuntimeError('Engine result did not match independent SHA-256 membership.')
if __name__=='__main__':main()
