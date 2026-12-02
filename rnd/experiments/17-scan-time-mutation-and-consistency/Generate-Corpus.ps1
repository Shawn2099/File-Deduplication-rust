# Generate base corpus for scan-time mutation and repeated-run consistency tests.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency'
$data = Join-Path $root 'data'

if (Test-Path -LiteralPath $data) { throw "Corpus already exists; refusing to overwrite: $data" }
New-Item -ItemType Directory -Force -Path $data | Out-Null

function New-Text {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][AllowEmptyString()][string]$Content)
    $dir = Split-Path -Parent $Path
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    [IO.File]::WriteAllText($Path, $Content, (New-Object System.Text.UTF8Encoding($false)))
}

# Base files: 60 unique + 20 duplicate pairs
for ($i = 0; $i -lt 60; $i++) {
    New-Text -Path (Join-Path $data ("base\unique-{0:D3}.txt" -f $i)) -Content ("BASE UNIQUE $i " * 30)
}
$dupContent = 'BASE DUPLICATE CONTENT ' * 40
for ($i = 0; $i -lt 20; $i++) {
    New-Text -Path (Join-Path $data ("base\dup-{0:D3}-a.txt" -f $i)) -Content $dupContent
    New-Text -Path (Join-Path $data ("base\dup-{0:D3}-b.txt" -f $i)) -Content $dupContent
}

# Mutation script: modifies files while a scan is running
$mutateDuring = @'
# Run this in a separate window while czkawka is scanning the base folder.
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$end = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $end) {
    try {
        # append to a file
        Add-Content -LiteralPath (Join-Path $base 'unique-000.txt') -Value 'APPENDED DURING SCAN' -Encoding UTF8
        # truncate a file
        [IO.File]::WriteAllText((Join-Path $base 'unique-001.txt'), 'TRUNCATED', (New-Object System.Text.UTF8Encoding($false)))
        # rename
        $p = Join-Path $base 'unique-002.txt'
        if (Test-Path -LiteralPath $p) { Rename-Item -LiteralPath $p -NewName 'unique-002-renamed.txt' }
        # create new file
        [IO.File]::WriteAllText((Join-Path $base 'created-during-scan.txt'), 'CREATED DURING SCAN', (New-Object System.Text.UTF8Encoding($false)))
    } catch { }
    Start-Sleep -Milliseconds 200
}
Write-Host 'Mutation window finished.'
'@
New-Text -Path (Join-Path $root 'Mutate-During-Scan.ps1') -Content $mutateDuring

# Repeated-run consistency script
$repeat = @'
# Runs czkawka multiple times and compares group counts.
$exe = 'C:\Dedup-Development\engine\czkawka_cli.exe'
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$outDir = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\runs'
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$counts = @()
for ($i = 1; $i -le 5; $i++) {
    $json = Join-Path $outDir ("run-$i.json")
    $args = "dup -d `"$base`" -m 1 -s HASH -t BLAKE3 -H -N -W -p `"$json`""
    & $exe $args.Split(' ') 2>&1 | Out-Null
    $obj = Get-Content $json -Raw | ConvertFrom-Json
    $groups = 0
    foreach ($prop in $obj.PSObject.Properties) { $groups += @($prop.Value).Count }
    $counts += $groups
    Write-Host "Run $i groups=$groups"
}
Write-Host ("Counts: " + ($counts -join ', '))
if (($counts | Sort-Object -Unique).Count -eq 1) { Write-Host 'CONSISTENT' } else { Write-Host 'INCONSISTENT' }
'@
New-Text -Path (Join-Path $root 'Run-Repeated-Scans.ps1') -Content $repeat

# Independent SHA-256 ground truth script
$gt = @'
# Computes independent SHA-256 duplicate groups for the base folder.
$base = 'C:\Dedup-Development\experiments\17-scan-time-mutation-and-consistency\data\base'
$files = Get-ChildItem -LiteralPath $base -Recurse -File
$map = @{}
foreach ($f in $files) {
    $h = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if (-not $map.ContainsKey($h)) { $map[$h] = @() }
    $map[$h] += $f.FullName
}
$groups = $map.GetEnumerator() | Where-Object { $_.Value.Count -gt 1 } | ForEach-Object {
    [pscustomobject]@{ sha256 = $_.Key; count = $_.Value.Count; paths = $_.Value }
}
$groups | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path (Split-Path $base -Parent) 'sha256-ground-truth.json') -Encoding UTF8
Write-Host "SHA-256 duplicate groups: $($groups.Count)"
'@
New-Text -Path (Join-Path $root 'Generate-GroundTruth.ps1') -Content $gt

$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host ("Created " + $files.Count + " files, " + [Math]::Round($bytes/1MB,2) + " MB under " + $data)