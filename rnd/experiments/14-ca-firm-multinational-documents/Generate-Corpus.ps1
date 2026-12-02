# Generate synthetic CA-firm multinational document corpus.
# Covers India, USA, UK, UAE, Saudi Arabia, Australia, Mauritius and other jurisdictions.
# All files are synthetic placeholders; no real client data.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\14-ca-firm-multinational-documents'
$data = Join-Path $root 'data'

if (Test-Path -LiteralPath $data) { throw "Corpus already exists; refusing to overwrite: $data" }
New-Item -ItemType Directory -Force -Path $data | Out-Null

function New-Text {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][AllowEmptyString()][string]$Content)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    [IO.File]::WriteAllText($Path, $Content, (New-Object System.Text.UTF8Encoding($false)))
}

function New-RandomBytesFile {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][int]$Size, [int]$Seed = 1)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    $rng = New-Object System.Random($Seed)
    $buf = New-Object byte[] ([Math]::Min($Size, 1048576))
    $fs = [IO.File]::Open($Path, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $remaining = $Size
        while ($remaining -gt 0) {
            $chunk = [Math]::Min($remaining, $buf.Length)
            if ($chunk -eq $buf.Length) { $rng.NextBytes($buf); $fs.Write($buf, 0, $chunk) }
            else { $tmp = New-Object byte[] $chunk; $rng.NextBytes($tmp); $fs.Write($tmp, 0, $chunk) }
            $remaining -= $chunk
        }
    } finally { $fs.Dispose() }
}

function DocContent {
    param([string]$Client, [string]$Country, [string]$DocType, [string]$Year, [string]$Extra = '')
    return @"
SYNTHETIC CA FIRM DOCUMENT
Client: $Client
Jurisdiction: $Country
Document: $DocType
Period/Year: $Year
Prepared by: Synthetic CA Firm
Status: Draft for testing only
Notes: $Extra
Generated: $(Get-Date -Format 'yyyy-MM-dd')
"@
}

# Jurisdictions and clients
$clients = @(
    @{ Country='India'; Name='ABC Pvt Ltd' },
    @{ Country='India'; Name='XYZ LLP' },
    @{ Country='India'; Name='PQR Industries Ltd' },
    @{ Country='USA'; Name='Acme Inc' },
    @{ Country='USA'; Name='Global Tech LLC' },
    @{ Country='UK'; Name='British Co Ltd' },
    @{ Country='UK'; Name='London Services LLP' },
    @{ Country='UAE'; Name='Gulf Trading LLC' },
    @{ Country='UAE'; Name='Dubai Holdings Ltd' },
    @{ Country='Saudi Arabia'; Name='Riyadh Manufacturing Co' },
    @{ Country='Saudi Arabia'; Name='Jeddah Services LLC' },
    @{ Country='Australia'; Name='Sydney Services Pty Ltd' },
    @{ Country='Australia'; Name='Melbourne Tech Pty Ltd' },
    @{ Country='Mauritius'; Name='Mauritius Holdings Ltd' },
    @{ Country='Mauritius'; Name='Port Louis Investments' },
    @{ Country='Singapore'; Name='Singapore Pte Ltd' },
    @{ Country='Hong Kong'; Name='HK Trading Ltd' }
)
$years = @('FY2023-24','FY2024-25')

# Document type catalogue: Name, RelativeFolder, Extension
$docTypes = @(
    # India - GST
    @{ Name='GSTR-1 Sales Return'; Folder='GST'; Ext='xlsx' },
    @{ Name='GSTR-3B Summary'; Folder='GST'; Ext='xlsx' },
    @{ Name='GSTR-9 Annual Return'; Folder='GST'; Ext='pdf' },
    @{ Name='GSTR-9C Reconciliation'; Folder='GST'; Ext='pdf' },
    @{ Name='E-Invoice Register'; Folder='GST'; Ext='csv' },
    @{ Name='E-Way Bill Register'; Folder='GST'; Ext='csv' },
    # India - Income Tax
    @{ Name='ITR-1 Sahaj'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='ITR-3 Business Return'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='ITR-4 Sugam'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='Form 16 Salary Certificate'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='Form 26AS Tax Credit'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='AIS Annual Information'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='TIS Taxpayer Information'; Folder='IncomeTax'; Ext='pdf' },
    @{ Name='Advance Tax Challan'; Folder='IncomeTax'; Ext='pdf' },
    # India - TDS
    @{ Name='TDS Return 24Q'; Folder='TDS'; Ext='txt' },
    @{ Name='TDS Return 26Q'; Folder='TDS'; Ext='txt' },
    @{ Name='TDS Return 27Q'; Folder='TDS'; Ext='txt' },
    @{ Name='Form 16A TDS Certificate'; Folder='TDS'; Ext='pdf' },
    @{ Name='Form 16B Property TDS'; Folder='TDS'; Ext='pdf' },
    # India - Audit
    @{ Name='Tax Audit Report 3CA'; Folder='Audit'; Ext='pdf' },
    @{ Name='Tax Audit Report 3CB'; Folder='Audit'; Ext='pdf' },
    @{ Name='Form 3CD Statement'; Folder='Audit'; Ext='pdf' },
    @{ Name='Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    @{ Name='CARO Report'; Folder='Audit'; Ext='pdf' },
    @{ Name='Audit Working Papers'; Folder='Audit'; Ext='xlsx' },
    # India - Accounting
    @{ Name='Trial Balance'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Balance Sheet'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Profit and Loss Statement'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Cash Flow Statement'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='General Ledger'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Journal Voucher Register'; Folder='Accounting'; Ext='csv' },
    # India - Payroll
    @{ Name='Salary Register'; Folder='Payroll'; Ext='xlsx' },
    @{ Name='PF Challan'; Folder='Payroll'; Ext='pdf' },
    @{ Name='ESI Challan'; Folder='Payroll'; Ext='pdf' },
    @{ Name='Professional Tax Return'; Folder='Payroll'; Ext='pdf' },
    # India - Bank
    @{ Name='Bank Statement'; Folder='Bank'; Ext='pdf' },
    @{ Name='Bank Reconciliation'; Folder='Bank'; Ext='xlsx' },
    # India - KYC
    @{ Name='PAN Card Copy'; Folder='KYC'; Ext='jpg' },
    @{ Name='Aadhaar Card Copy'; Folder='KYC'; Ext='jpg' },
    @{ Name='GST Registration Certificate'; Folder='KYC'; Ext='pdf' },
    @{ Name='Incorporation Certificate'; Folder='KYC'; Ext='pdf' },
    # India - Compliance
    @{ Name='ROC Annual Filing MGT-7'; Folder='Compliance'; Ext='pdf' },
    @{ Name='ROC Financial Filing AOC-4'; Folder='Compliance'; Ext='pdf' },
    @{ Name='MSME Return'; Folder='Compliance'; Ext='pdf' },
    # USA
    @{ Name='Form 1040 Individual Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Form 1120 Corporate Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Form 1065 Partnership Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Schedule C Profit Loss'; Folder='Tax'; Ext='pdf' },
    @{ Name='Form W-2 Wage Statement'; Folder='Tax'; Ext='pdf' },
    @{ Name='Form 1099 Misc'; Folder='Tax'; Ext='pdf' },
    @{ Name='Schedule K-1'; Folder='Tax'; Ext='pdf' },
    @{ Name='Form 941 Payroll Tax'; Folder='Tax'; Ext='pdf' },
    @{ Name='State Income Tax Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='FBAR Report'; Folder='Tax'; Ext='pdf' },
    @{ Name='FATCA Report'; Folder='Tax'; Ext='pdf' },
    @{ Name='US GAAP Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='SOX Internal Controls'; Folder='Audit'; Ext='pdf' },
    @{ Name='US Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # UK
    @{ Name='CT600 Corporation Tax'; Folder='Tax'; Ext='pdf' },
    @{ Name='VAT Return'; Folder='Tax'; Ext='xlsx' },
    @{ Name='Self Assessment SA100'; Folder='Tax'; Ext='pdf' },
    @{ Name='PAYE Submission'; Folder='Tax'; Ext='xml' },
    @{ Name='P60 Certificate'; Folder='Tax'; Ext='pdf' },
    @{ Name='P11D Benefits'; Folder='Tax'; Ext='pdf' },
    @{ Name='UK GAAP Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='UK Statutory Accounts'; Folder='Accounting'; Ext='pdf' },
    @{ Name='UK Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # UAE
    @{ Name='UAE VAT Return'; Folder='Tax'; Ext='xlsx' },
    @{ Name='UAE Corporate Tax Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Economic Substance Regulations'; Folder='Compliance'; Ext='pdf' },
    @{ Name='UBO Declaration'; Folder='Compliance'; Ext='pdf' },
    @{ Name='UAE IFRS Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='UAE Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # Saudi Arabia
    @{ Name='Zakat Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Saudi VAT Return'; Folder='Tax'; Ext='xlsx' },
    @{ Name='ZATCA E-Invoice'; Folder='Tax'; Ext='xml' },
    @{ Name='Saudi IFRS Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Saudi Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # Australia
    @{ Name='Business Activity Statement BAS'; Folder='Tax'; Ext='xlsx' },
    @{ Name='Instalment Activity Statement IAS'; Folder='Tax'; Ext='xlsx' },
    @{ Name='Australian Income Tax Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Superannuation Guarantee'; Folder='Payroll'; Ext='xlsx' },
    @{ Name='Australian Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Australian Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # Mauritius
    @{ Name='Mauritius Income Tax Return'; Folder='Tax'; Ext='pdf' },
    @{ Name='Mauritius VAT Return'; Folder='Tax'; Ext='xlsx' },
    @{ Name='Mauritius Financial Statements'; Folder='Accounting'; Ext='xlsx' },
    @{ Name='Mauritius Statutory Audit Report'; Folder='Audit'; Ext='pdf' },
    # Cross-border / advisory
    @{ Name='Transfer Pricing Documentation'; Folder='Advisory'; Ext='pdf' },
    @{ Name='Master File BEPS'; Folder='Advisory'; Ext='pdf' },
    @{ Name='Local File BEPS'; Folder='Advisory'; Ext='pdf' },
    @{ Name='CbCR Report'; Folder='Advisory'; Ext='xml' },
    @{ Name='FEMA Reporting'; Folder='Compliance'; Ext='pdf' },
    @{ Name='FLA Return'; Folder='Compliance'; Ext='pdf' },
    @{ Name='ECB Reporting'; Folder='Compliance'; Ext='pdf' },
    @{ Name='Due Diligence Report'; Folder='Advisory'; Ext='pdf' },
    @{ Name='Valuation Report'; Folder='Advisory'; Ext='pdf' },
    @{ Name='Forensic Audit Report'; Folder='Advisory'; Ext='pdf' },
    @{ Name='SOC 1 Report'; Folder='Audit'; Ext='pdf' },
    @{ Name='ISAE 3402 Report'; Folder='Audit'; Ext='pdf' }
)

# Generate client documents
foreach ($c in $clients) {
    $countryFolder = $c.Country -replace ' ',''
    foreach ($yr in $years) {
        foreach ($d in $docTypes) {
            # only include India-specific docs for India? For simplicity, generate all docs for all clients,
            # but prefix country-specific ones; here we generate all to maximize types.
            $clientFolder = Join-Path $data (Join-Path $countryFolder (Join-Path $c.Name $yr))
            $fileName = ($d.Name + ' - ' + $c.Name + ' - ' + $yr + '.' + $d.Ext) -replace '[\\/:*?"<>|]','_'
            $path = Join-Path $clientFolder (Join-Path $d.Folder $fileName)
            $content = DocContent -Client $c.Name -Country $c.Country -DocType $d.Name -Year $yr -Extra 'Client engagement document'
            New-Text -Path $path -Content $content
        }
    }
}

# Templates / common forms (duplicate content across clients)
$templateContent = "STANDARD ENGAGEMENT LETTER TEMPLATE`nThis is a reusable template used across clients.`n"
for ($i = 1; $i -le 5; $i++) {
    New-Text -Path (Join-Path $data ("Templates\Engagement-Letter-Template-v{0}.docx" -f $i)) -Content $templateContent
}
$checklistContent = "STANDARD AUDIT CHECKLIST`nTick marks and notes placeholder.`n" * 20
for ($i = 1; $i -le 8; $i++) {
    New-Text -Path (Join-Path $data ("Templates\Audit-Checklist-{0}.xlsx" -f $i)) -Content $checklistContent
}

# Scanned image duplicates (same bytes)
$img = New-Object byte[] 131072
(New-Object System.Random(999)).NextBytes($img)
$scanPaths = @(
    'Scanned\India\ABC Pvt Ltd\PAN-Card-Scan.jpg',
    'Scanned\India\ABC Pvt Ltd\Aadhaar-Card-Scan.jpg',
    'Scanned\USA\Acme Inc\Passport-Scan.jpg',
    'Scanned\UK\British Co Ltd\Company-Register-Scan.jpg',
    'Scanned\UAE\Gulf Trading LLC\Trade-License-Scan.jpg'
)
foreach ($p in $scanPaths) {
    $full = Join-Path $data $p
    $dir = Split-Path -Parent $full
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    [IO.File]::WriteAllBytes($full, $img)
}
# duplicate scanned image
$dupScan = Join-Path $data 'Scanned\India\ABC Pvt Ltd\PAN-Card-Scan (copy).jpg'
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dupScan) | Out-Null
[IO.File]::WriteAllBytes($dupScan, $img)

# Archive bundles (zip-like placeholders)
$zipContent = 'PK' + ('Z' * 10000)
for ($i = 1; $i -le 6; $i++) {
    New-Text -Path (Join-Path $data ("Archives\Client-Bundle-{0}.zip" -f $i)) -Content $zipContent
}

# Working papers
for ($i = 1; $i -le 20; $i++) {
    New-Text -Path (Join-Path $data ("WorkingPapers\WP-{0:D3}-Lead-Schedule.xlsx" -f $i)) -Content ("Working paper lead schedule $i" * 50)
}

# Summary
$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
    jurisdictions = ($clients | ForEach-Object { $_.Country } | Sort-Object -Unique)
    document_types = $docTypes.Count
} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host ("Created " + $files.Count + " files, " + [Math]::Round($bytes/1MB,2) + " MB under " + $data)