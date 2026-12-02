import argparse, hashlib, json, os, shutil, subprocess, time
from pathlib import Path
import psutil

BASE=Path(__file__).resolve().parent
RUN=BASE/'run-20261130-4g'
CORPUS=RUN/'corpus'
RUNS=RUN/'runs'
SIZE=2*1024**3
CHUNK=4*1024**2
CZ=Path(r'C:\Dedup-Development\experiments\59-rust-core-json-progress\build\release\czkawka-core-json-progress.exe')
FC=Path(r'C:\Dedup-Development\experiments\60-fclones-core-json-progress\target\release\fclones-core-json-progress.exe')

def sha(path):
 h=hashlib.sha256()
 with path.open('rb') as f:
  for b in iter(lambda:f.read(8*1024**2),b''): h.update(b)
 return h.hexdigest()
def prepare():
 if CORPUS.exists(): raise RuntimeError(f'Refusing to overwrite {CORPUS}')
 if shutil.disk_usage(str(BASE)).free < 12*1024**3: raise RuntimeError('Need at least 12 GiB free before generating 4 GiB corpus.')
 CORPUS.mkdir(parents=True)
 a=CORPUS/'pair-a.bin'; b=CORPUS/'pair-b.bin'; h=hashlib.sha256(); remaining=SIZE
 with a.open('wb') as f:
  while remaining:
   block=os.urandom(min(CHUNK,remaining)); f.write(block); h.update(block); remaining-=len(block)
 shutil.copyfile(a,b)
 d=h.hexdigest()
 manifest={'file_size_bytes':SIZE,'files':[{'path':str(a.resolve()),'sha256':d},{'path':str(b.resolve()),'sha256':d}],'expected_duplicate_groups':1}
 (RUN/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf-8')
 print(json.dumps({'prepared':True,'file_count':2,'each_file_bytes':SIZE,'total_bytes':2*SIZE,'sha256':d,'free_bytes_after':shutil.disk_usage(str(BASE)).free}))
def scan(engine):
 manifest=json.loads((RUN/'manifest.json').read_text(encoding='utf-8')); out=RUNS/engine
 if out.exists(): raise RuntimeError(f'Refusing to overwrite existing run {out}')
 if shutil.disk_usage(str(BASE)).free < 8*1024**3: raise RuntimeError('Less than 8 GiB free; refusing to scan.')
 for item in manifest['files']:
  p=Path(item['path'])
  if not p.is_file() or p.stat().st_size!=SIZE or sha(p)!=item['sha256']: raise RuntimeError(f'Input failed pre-scan SHA-256: {p}')
 out.mkdir(parents=True)
 if engine=='czkawka': cmd=[str(CZ),'--root',str(CORPUS),'--output-dir',str(out),'--threads','4']
 else: cmd=[str(FC),str(CORPUS),'--root',str(CORPUS),'--output-dir',str(out),'--threads','4','--hash-fn','blake3','--min','0','--hidden','--no-ignore','--match-links']
 start=time.perf_counter(); samplefile=(out/'resource-samples.jsonl').open('w',encoding='utf-8');
 with (out/'stdout.txt').open('wb') as so,(out/'stderr.txt').open('wb') as se:
  proc=subprocess.Popen(cmd,cwd=BASE,stdout=so,stderr=se); p=psutil.Process(proc.pid); peak=0; cpu=0
  while proc.poll() is None:
   t=time.perf_counter()
   try:
    pct=p.cpu_percent(interval=0.9); mi=p.memory_info(); ct=p.cpu_times(); io=p.io_counters(); cpu=ct.user+ct.system; peak=max(peak,mi.rss)
    samplefile.write(json.dumps({'elapsed_seconds':round(time.perf_counter()-start,3),'cpu_percent':pct,'cpu_seconds':cpu,'working_set_bytes':mi.rss,'io_read_bytes':io.read_bytes,'io_write_bytes':io.write_bytes})+'\n'); samplefile.flush()
   except (psutil.NoSuchProcess,psutil.AccessDenied): break
   if time.perf_counter()-t<1: time.sleep(1-(time.perf_counter()-t))
  code=proc.wait()
 samplefile.close(); elapsed=time.perf_counter()-start
 result=out/'results.json'; data=json.loads(result.read_text(encoding='utf-8'))
 if engine=='czkawka': actual={frozenset(str(Path(m['path']).resolve()).casefold() for m in g['members']) for g in data['groups']}; groups=len(data['groups']); warnings=len(data.get('warnings',[])); errors=len(data.get('errors',[]))
 else: actual={frozenset(str(Path(p.replace('\\\\','\\')).resolve()).casefold() for p in g['files']) for g in data['groups']}; groups=len(data['groups']); ev=[json.loads(x) for x in (out/'progress.jsonl').read_text(encoding='utf-8').splitlines()]; warnings=sum(e.get('event')=='diagnostic' and e.get('level')=='warning' for e in ev); errors=sum(e.get('event')=='diagnostic' and e.get('level')=='error' for e in ev)
 expected={frozenset(str(Path(x['path']).resolve()).casefold() for x in manifest['files'])}
 samples=[json.loads(x) for x in (out/'resource-samples.jsonl').read_text(encoding='utf-8').splitlines()]
 summary={'engine':engine,'command':cmd,'exit_code':code,'elapsed_seconds':round(elapsed,3),'process_cpu_seconds':samples[-1]['cpu_seconds'] if samples else None,'peak_working_set_bytes':max((x['working_set_bytes'] for x in samples),default=None),'io_read_bytes':samples[-1]['io_read_bytes'] if samples else None,'io_write_bytes':samples[-1]['io_write_bytes'] if samples else None,'resource_samples':len(samples),'duplicate_groups':groups,'expected_groups':1,'membership_match':actual==expected,'warnings':warnings,'errors':errors,'result_bytes':result.stat().st_size,'result_sha256':sha(result)}
 # Verify the generated inputs are intact after the read-only scan.
 summary['corpus_unchanged']=all(Path(x['path']).stat().st_size==SIZE and sha(Path(x['path']))==x['sha256'] for x in manifest['files'])
 (out/'summary.json').write_text(json.dumps(summary,indent=2)+'\n',encoding='utf-8'); print(json.dumps(summary,indent=2))
 if code!=0 or not summary['membership_match'] or not summary['corpus_unchanged']: raise RuntimeError('Run failed exit/result/integrity verification.')
if __name__=='__main__':
 ap=argparse.ArgumentParser(); ap.add_argument('action',choices=['prepare','scan']); ap.add_argument('--engine',choices=['czkawka','fclones']); args=ap.parse_args()
 try:
  if args.action=='prepare': prepare()
  else:
   if not args.engine: raise RuntimeError('scan requires --engine')
   scan(args.engine)
 except Exception as e:
  print(json.dumps({'status':'failed_or_incomplete','error':str(e)})); raise
