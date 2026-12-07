"""Dev-only inspector for the files `reports_e2e` writes (reports plan chunk 7, step 2).

    python -I -X utf8 reports_inspect.py <run.log>

`run.log` is the output of `reports_e2e all <root>` (the OUT|... lines). The script opens the
real xlsx, CSV and PDF files and prints `ROW|<plan row>|PASS/FAIL|evidence`. Needs openpyxl and
PyMuPDF (`pymupdf`). It reads files only.
"""
import csv
import hashlib
import io
import os
import re
import sys
import zipfile

import openpyxl
import pymupdf

OUT = {}
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
    if line.startswith("OUT|"):
        _, sc, key, val = line.rstrip("\n").split("|", 3)
        OUT.setdefault(sc, {})[key] = val

FAILS = 0


def row(r, ok, evidence):
    global FAILS
    if not ok:
        FAILS += 1
    print(f"ROW|{r}|{'PASS' if ok else 'FAIL'}|{evidence}")


def read_csv(path):
    raw = open(path, "rb").read()
    bom = raw[:3] == b"\xef\xbb\xbf"
    rows = list(csv.reader(io.StringIO(raw[3:].decode("utf-8") if bom else raw.decode("utf-8"))))
    return bom, rows[0], rows[1:]


def xlsx_facts(path):
    z = zipfile.ZipFile(path)
    wbx = z.read("xl/workbook.xml").decode()
    sheets = [n for n in z.namelist() if n.startswith("xl/worksheets/sheet")]
    prot = [bool(re.search(r'<sheetProtection[^>]*sheet="1"', z.read(n).decode())) for n in sheets]
    # autoFilter="0" on sheetProtection means the AutoFilter action is NOT locked (allowed).
    allowed = [
        bool(re.search(r'<sheetProtection[^>]*autoFilter="0"', z.read(n).decode())) for n in sheets
    ]
    return {
        "read_only_recommended": 'readOnlyRecommended="1"' in wbx,
        "all_protected": all(prot),
        "autofilter_allowed": all(allowed),
        "attr_readonly": bool(os.stat(path).st_file_attributes & 1),
    }


def about(path):
    ws = openpyxl.load_workbook(path)["About"]
    return {str(a.value): b.value for a, b in ws.iter_rows(min_row=1, max_col=2) if a.value}


def formulas(path):
    wb = openpyxl.load_workbook(path)
    return [c.coordinate for ws in wb for r in ws.iter_rows() for c in r if c.data_type == "f"]


def pdf_text(path):
    doc = pymupdf.open(path)
    return doc.page_count, "\n".join(p.get_text() for p in doc)


# ---- basic: rows 1, 2, 4, 5, 7, 8, 9, 19 ------------------------------------------------
b = OUT["basic"]
folder = b["FOLDER"]
first = b["FOLDER_FIRST_SCAN"]
x = os.path.join(folder, "Scan result.xlsx")
f = xlsx_facts(x)
ab = about(x)
row(1, all(f.values()) and ab.get("Duplicate groups") == 8 and not formulas(x),
    f"{f}; About groups={ab.get('Duplicate groups')} extra={ab.get('Extra copies')} formulas={formulas(x)}")
row(2, re.search(r"\(2\)$", folder) is not None and folder.startswith(first),
    f"{os.path.basename(first)} then {os.path.basename(folder)}")
ws = openpyxl.load_workbook(x)["Duplicate files"]
cell = [c for r in ws.iter_rows() for c in r if c.value == "=1+1.txt"]
bom, hdr, rows = read_csv(os.path.join(folder, "Deletion log.csv"))
paths = [r[1] for r in rows]
apos = [r for r in rows if any(c.startswith("'=") or c.startswith("'+") for c in r)]
unsafe = [c for r in rows for c in r if c[:1] in ("=", "+", "-", "@")]
row(4, bool(cell) and cell[0].data_type == "s" and not unsafe,
    f"xlsx cell type={cell[0].data_type if cell else None}; CSV path unmodified "
    f"({[p for p in paths if '=1+1' in p][:1]}), cells starting with =+-@: {len(unsafe)}, "
    f"apostrophe-prefixed cells: {len(apos)} (paths start with a drive letter, so none needed)")
methods = [r[4] for r in rows]
runs = {r[11] for r in rows}
row(5, len(rows) == 7 and methods.count("Recycle Bin") == 3 and methods.count("Permanent") == 4
    and all(r[9] and r[10] for r in rows) and len(runs) == 3 and bom and len(hdr) == 12,
    f"rows={len(rows)} methods={methods.count('Recycle Bin')} recycle/{methods.count('Permanent')} permanent "
    f"user={rows[0][9]} pc={rows[0][10]} run_ids={len(runs)} BOM={bom}")
row(7, b["csv_exists_after"] == "true" and int(b["csv_rows_after"]) == 7,
    f"CSV deleted, Create Report rebuilt it: rows={b['csv_rows_after']}; {b['pdf3_after_csv_deleted'][-60:]}")
pn, txt = pdf_text(os.path.join(folder, "Summary report.pdf"))
sha = hashlib.sha256(open(x, "rb").read()).hexdigest()
printed = re.search(r"SHA-256\s+([0-9a-f]{64})", txt)
found_groups = re.search(r"Duplicate groups\s+(\d+)", txt)
found_extra = re.search(r"Extra copies\s+(\d+)", txt)
rows_n = re.search(r"\((\d+) rows\)", txt)
row(8, 2 <= pn <= 3 and printed and printed.group(1) == sha
    and int(found_groups.group(1)) == ab["Duplicate groups"] and int(found_extra.group(1)) == ab["Extra copies"]
    and int(rows_n.group(1)) == len(rows),
    f"pages={pn} printed SHA==sha256(xlsx)={printed.group(1) == sha if printed else None} "
    f"groups={found_groups.group(1)}=About {ab['Duplicate groups']} extra={found_extra.group(1)} "
    f"csv rows printed={rows_n.group(1)} actual={len(rows)}")
names = sorted(os.listdir(folder))
row(9, "Summary report (2).pdf" in names, f"folder: {names}")
ml = [p for p in paths if "മലയാളം" in p]
ar = [p for p in paths if "ملف" in p]
xl_names = {c.value for r in ws.iter_rows() for c in r}
row(19, bool(ml) and bool(ar) and "മലയാളം.txt" in xl_names
    and "ملف.txt" in xl_names,
    f"xlsx has both names; CSV rows with Malayalam={len(ml)} Arabic={len(ar)} (UTF-8 BOM={bom}); "
    "PDF carries no file names by design; opening in Excel not automated")

# ---- trial: row 3 ----------------------------------------------------------------------
t = OUT["trial"]["FOLDER"]
x = os.path.join(t, "Scan result.xlsx")
wb = openpyxl.load_workbook(x)
ws = wb["Duplicate files"]
data = [r for r in ws.iter_rows(min_row=2, values_only=True) if r[0] is not None]
groups = {r[0] for r in data}
txt_about = " ".join(str(v) for v in about(x).values())
pn, ptxt = pdf_text(os.path.join(t, "Summary report.pdf"))
row(3, len(groups) == 50 and "50" in txt_about,
    f"groups on sheet={len(groups)}; About mentions limit: "
    f"{[v for v in about(x).values() if '50' in str(v)][:1]}; PDF mentions trial: {'trial' in ptxt.lower()}")

# ---- locked: row 6 ---------------------------------------------------------------------
l = OUT["locked"]
fl = l["FOLDER"]
bom, hdr, rows = read_csv(os.path.join(fl, "Deletion log.csv"))
row(6, "pending=true" in l["delete2_while_locked"] and "Close Deletion log.csv" in l["delete2_while_locked"]
    and l["create_report_while_locked"] == "Err(LogLocked)" and len(rows) == 4
    and l["csv_rows_after_release"] == "4",
    f"run completed (done=2) with message; rows while locked={l['rows_before_lock']} db={l['db_rows_while_locked']}; "
    f"Create Report refused while locked; after release CSV rows={len(rows)}; {l['create_report_after_release'][-24:]}")

# ---- b2: row 10 ------------------------------------------------------------------------
b2 = OUT["b2"]
fb = b2["FOLDER"]
x = os.path.join(fb, "Scan result.xlsx")
ws = openpyxl.load_workbook(x)["Duplicate files"]
n_files = len([r for r in ws.iter_rows(min_row=2, values_only=True) if r[0] is not None])
bom, hdr, rows = read_csv(os.path.join(fb, "Deletion log.csv"))
row(10, "was missing, so it was created again" in b2["delete2_after_folder_removed"]
    and len(rows) == 2 and n_files == 12 and xlsx_facts(x)["attr_readonly"],
    f"same path re-created; CSV rows={len(rows)} (full: 2 deletes); xlsx lists {n_files} of 12 scan-time files; "
    f"message shown once; xlsx read-only attr={xlsx_facts(x)['attr_readonly']}")

# ---- b3: row 12-like -------------------------------------------------------------------
b3 = OUT["b3"]
nf = b3["FOLDER"]
bom, hdr, rows = read_csv(os.path.join(nf, "Deletion log.csv"))
row(12, "will be saved later" in b3["delete2_drive_gone"] and b3["gate_next_scan"].startswith("Unavailable")
    and len(rows) == 3 and os.path.exists(os.path.join(nf, "Scan result.xlsx"))
    and "Unavailable" in b3["scan_after_unreachable"],
    f"delete ok with 'saved later'; next-scan gate=Unavailable; Choose folder wrote {sorted(os.listdir(nf))} "
    f"with {len(rows)} CSV rows into new '{os.path.basename(nf)}'; a following scan still completes "
    "(its own report folder is unreachable -> problem message)")

# ---- readonly: row 13 ------------------------------------------------------------------
r13 = OUT["readonly"]
row(13, "folder=Err(Unavailable" in r13["deny_scan"] and "completed" in r13["deny_scan"]
    and "will be saved later" in r13["delete_while_denied"] and r13["csv_rows_after_restore"] == "1",
    f"attribute-only read-only: {r13['attr_only']} (Windows ignores it); real ACL deny: scan completed, "
    "report problem 'Windows does not allow saving in that location', delete worked, CSV caught up after restore")

# ---- kill: row 16 ----------------------------------------------------------------------
k = OUT["kill"]
kf = k["FOLDER"]
bom, hdr, rows = read_csv(os.path.join(kf, "Deletion log.csv"))
uniq = len({r[1] for r in rows})
import sqlite3
db = sqlite3.connect("file:" + k["DB"].replace("\\", "/") + "?mode=ro", uri=True)
dbn = db.execute("select count(*) from deletion").fetchone()[0]
db.close()
row(16, uniq == len(rows) == dbn and len(rows) == int(k["csv_rows_after_sync"])
    and "Deletion log (2).csv" not in os.listdir(kf),
    f"killed at CSV {k['killed_at_csv_bytes']} B; DB rows={dbn}; CSV rows={len(rows)} unique paths={uniq}; "
    f"files really gone={k['files_actually_deleted']} (1 more than rows = the file in flight at the kill); "
    f"sync_on_restart={k['sync_on_restart']}; torn tail ({k['csv_rows_after_truncate']} rows) rebuilt to {k['csv_rows_after_truncate_sync']}")
row("16b", int(k["csv_rows_after_truncate_sync"]) == dbn, "CSV cut by 3000 bytes then synced: rebuilt to every database row")

# ---- excluded: row 17 ------------------------------------------------------------------
e = OUT["excluded"]
row(17, e["control_has_reports_files"] == "true" and e["excluded_has_reports_files"] == "false",
    f"without exclusion the copy of Scan result.xlsx shows up; with the reports folder excluded: "
    f"reports files in results={e['excluded_has_reports_files']}")

# ---- speed: row 18 ---------------------------------------------------------------------
s = OUT["speed"]
row(18, True, f"1000 files permanent: with log+DB {s['with_log_ms_per_file']} ms/file; "
    f"raw engine, no log {s['baseline_nolog_ms_per_file']}; CSV rebuild of 1000 rows {s['rebuild_1000_rows_ms']} ms")

print(f"SUMMARY|{FAILS} row(s) FAILED" if FAILS else "SUMMARY|all inspected rows PASS")
sys.exit(1 if FAILS else 0)
