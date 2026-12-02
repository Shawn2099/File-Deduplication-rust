import hashlib, json
from pathlib import Path
base=Path(r"experiments/62-engine-choice-100k/run-20261130-100k")
manifest=json.loads((base/"manifest.json").read_text(encoding="utf-8"))["files"]
expected={row["relative_path"]:row for row in manifest}
found={p.relative_to(base/"corpus").as_posix():p for p in (base/"corpus").rglob("*") if p.is_file()}
changed=[]
for i,(rel,p) in enumerate(found.items(),1):
    row=expected.get(rel)
    if row is None or p.stat().st_size!=row["size"] or hashlib.sha256(p.read_bytes()).hexdigest()!=row["sha256"]:
        changed.append(rel)
report={"expected_files":len(expected),"found_files":len(found),"changed_or_missing":len(set(expected)-set(found))+len(changed),"extra_files":len(set(found)-set(expected)),"passed":len(expected)==len(found) and not changed and set(expected)==set(found)}
(base/"corpus-integrity-after.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
print(json.dumps(report))
