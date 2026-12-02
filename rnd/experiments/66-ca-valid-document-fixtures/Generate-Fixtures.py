from __future__ import annotations

import hashlib
import json
import zipfile
from pathlib import Path

from docx import Document
from openpyxl import Workbook, load_workbook

BASE = Path(__file__).resolve().parent
RUN = BASE / "run-20261130"
CORPUS = RUN / "corpus"


def pdf_bytes(text: str) -> bytes:
    escaped = text.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)")
    stream = f"BT /F1 12 Tf 72 720 Td ({escaped}) Tj ET".encode("ascii")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        b"<< /Length " + str(len(stream)).encode() + b" >>\nstream\n" + stream + b"\nendstream",
    ]
    out = bytearray(b"%PDF-1.4\n")
    offsets = [0]
    for i, obj in enumerate(objects, 1):
        offsets.append(len(out))
        out.extend(f"{i} 0 obj\n".encode() + obj + b"\nendobj\n")
    xref = len(out)
    out.extend(f"xref\n0 {len(offsets)}\n0000000000 65535 f \n".encode())
    for offset in offsets[1:]:
        out.extend(f"{offset:010d} 00000 n \n".encode())
    out.extend(f"trailer\n<< /Size {len(offsets)} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
    return bytes(out)


def hashfile(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def main() -> None:
    if CORPUS.exists():
        raise SystemExit(f"Refusing to overwrite existing generated corpus: {CORPUS}")
    CORPUS.mkdir(parents=True)
    files: list[Path] = []

    pdf = pdf_bytes("Synthetic CA audit report, FY2025-26")
    for rel in ["ClientA/FY2025-26/Audit/report.pdf", "ClientB/FY2025-26/Archive/audit-copy.pdf"]:
        p = CORPUS / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(pdf)
        files.append(p)

    xlsx_paths = [CORPUS / "ClientA/Accounts/trial-balance.xlsx", CORPUS / "ClientB/Archive/trial-balance-copy.xlsx"]
    for p in xlsx_paths:
        p.parent.mkdir(parents=True, exist_ok=True)
        wb = Workbook()
        ws = wb.active
        ws.title = "Trial Balance"
        ws.append(["Account", "Debit", "Credit"])
        ws.append(["1000 - Cash", 12500.0, 0.0])
        ws.append(["2000 - Payables", 0.0, 12500.0])
        wb.save(p)
        files.append(p)

    docx_paths = [CORPUS / "ClientA/Tax/GST-return.docx", CORPUS / "ClientC/Archive/GST-return-copy.docx"]
    for p in docx_paths:
        p.parent.mkdir(parents=True, exist_ok=True)
        doc = Document()
        doc.add_heading("GST Return Working Paper", level=1)
        doc.add_paragraph("Synthetic client record for duplicate detection validation.")
        doc.save(p)
        files.append(p)

    csv_content = b"invoice,date,net,tax\nINV-1001,2025-04-01,1000.00,180.00\n"
    for rel in ["ClientA/Invoices/invoices.csv", "ClientB/Archive/invoices-copy.csv"]:
        p = CORPUS / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(csv_content)
        files.append(p)

    xml_content = b'<?xml version="1.0" encoding="UTF-8"?><ledger><entry id="1"><debit>100</debit><credit>100</credit></entry></ledger>'
    for rel in ["ClientA/Books/ledger.xml", "ClientC/Archive/ledger-copy.xml"]:
        p = CORPUS / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(xml_content)
        files.append(p)

    archive_paths = [CORPUS / "ClientA/Backups/month-end.zip", CORPUS / "ClientB/Archive/month-end-copy.zip"]
    for p in archive_paths:
        p.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(p, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            zf.writestr("backup/ledger.csv", csv_content)
            zf.writestr("backup/manifest.txt", "Synthetic accounting backup fixture\n")
        files.append(p)

    # Same-size, different-content control.
    negdir = CORPUS / "Controls"
    negdir.mkdir()
    (negdir / "same-size-a.bin").write_bytes(b"CA-LEDGER-CONTROL-0001")
    (negdir / "same-size-b.bin").write_bytes(b"CA-LEDGER-CONTROL-0002")
    files.extend([negdir / "same-size-a.bin", negdir / "same-size-b.bin"])

    # A byte-level duplicate of a workbook under a temporary backup suffix.
    temp_copy = CORPUS / "ClientA/Accounts/~$trial-balance.xlsx.bak"
    temp_copy.write_bytes(xlsx_paths[0].read_bytes())
    files.append(temp_copy)

    # Validate that the generated office formats and archives are structurally readable.
    for p in xlsx_paths:
        load_workbook(p, read_only=True).close()
    for p in docx_paths:
        Document(p)
    for p in archive_paths:
        with zipfile.ZipFile(p) as zf:
            assert zf.testzip() is None
    for p in files:
        if p.suffix.lower() == ".pdf":
            b = p.read_bytes()
            assert b.startswith(b"%PDF-1.4") and b"startxref" in b and b"%%EOF" in b

    records = [{"path": str(p.resolve()), "size": p.stat().st_size, "sha256": hashfile(p)} for p in files]
    (RUN / "sha256-manifest.json").write_text(json.dumps({"file_count": len(records), "files": records}, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"corpus": str(CORPUS), "file_count": len(files), "total_bytes": sum(r["size"] for r in records), "max_path_chars": max(len(r["path"]) for r in records), "generated_format_checks": {"pdf_header_and_xref": "pass", "xlsx_openpyxl_load": "pass", "docx_python_docx_load": "pass", "zip_testzip": "pass"}}, indent=2))


if __name__ == "__main__":
    main()
