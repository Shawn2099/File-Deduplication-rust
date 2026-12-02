# Generate a real-world-like synthetic corpus for Dedup/Czkawka validation.
# Read-only against all other data; writes only under this experiment folder.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\12-real-world-like-corpus'
$data = Join-Path $root 'data'

if (Test-Path -LiteralPath $data) {
    throw "Corpus already exists; refusing to overwrite: $data"
}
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

# --- Duplicate groups (content-identical files with different names/locations) ---

$reportText = ('Annual report 2026 - financial summary and notes. ' * 2000)
New-Text -Path (Join-Path $data 'Documents\Reports\Annual-Report-2026.pdf') -Content $reportText
New-Text -Path (Join-Path $data 'Documents\Reports\Annual-Report-2026 (copy).pdf') -Content $reportText
New-Text -Path (Join-Path $data 'Documents\Reports\renamed-report-2026.pdf') -Content $reportText
New-Text -Path (Join-Path $data 'Downloads\Annual-Report-2026.pdf') -Content $reportText

$notesText = "Meeting notes`n- action items`n- owners`n- deadlines`n" * 100
New-Text -Path (Join-Path $data 'Documents\Notes\meeting-notes.txt') -Content $notesText
New-Text -Path (Join-Path $data 'Archive\2026\meeting-notes-backup.txt') -Content $notesText
New-Text -Path (Join-Path $data 'Downloads\meeting-notes (1).txt') -Content $notesText

$photoBytes = New-Object byte[] 262144
(New-Object System.Random(77)).NextBytes($photoBytes)
foreach ($p in @('Images\Photos','Images\DCIM\2026','Pictures\vacation')) { New-Item -ItemType Directory -Force -Path (Join-Path $data $p) | Out-Null }
[IO.File]::WriteAllBytes((Join-Path $data 'Images\Photos\IMG_0001.jpg'), $photoBytes)
[IO.File]::WriteAllBytes((Join-Path $data 'Images\Photos\IMG_0001 (copy).jpg'), $photoBytes)
[IO.File]::WriteAllBytes((Join-Path $data 'Images\DCIM\2026\photo-duplicate.jpg'), $photoBytes)
[IO.File]::WriteAllBytes((Join-Path $data 'Pictures\vacation\IMG_0001.jpg'), $photoBytes)

$clipSize = 5 * 1024 * 1024
New-RandomBytesFile -Path (Join-Path $data 'Media\Videos\clip-001.mp4') -Size $clipSize -Seed 9001
New-RandomBytesFile -Path (Join-Path $data 'Media\Videos\clip-001 (copy).mp4') -Size $clipSize -Seed 9001
New-RandomBytesFile -Path (Join-Path $data 'Backup\Media\clip-001.mp4') -Size $clipSize -Seed 9001

$sourceText = "package main`n`nfunc main() { println(`"hello`") }`n" * 50
New-Text -Path (Join-Path $data 'Code\app.go') -Content $sourceText
New-Text -Path (Join-Path $data 'Code\backup\app.go.bak') -Content $sourceText
New-Text -Path (Join-Path $data 'Archive\src\app-copy.go') -Content $sourceText

$archiveSize = 2 * 1024 * 1024
New-RandomBytesFile -Path (Join-Path $data 'Archives\data-backup.zip') -Size $archiveSize -Seed 55
New-RandomBytesFile -Path (Join-Path $data 'Archives\data-backup (1).zip') -Size $archiveSize -Seed 55
New-RandomBytesFile -Path (Join-Path $data 'Downloads\data-backup.zip') -Size $archiveSize -Seed 55

$installerSize = 8 * 1024 * 1024
New-RandomBytesFile -Path (Join-Path $data 'Downloads\installer-v2.exe') -Size $installerSize -Seed 700
New-RandomBytesFile -Path (Join-Path $data 'Downloads\installer-v2 (copy).exe') -Size $installerSize -Seed 700

$deepContent = 'DEEP DUPLICATE CONTENT ' * 1000
New-Text -Path (Join-Path $data 'A\B\C\D\E\deep-duplicate.bin') -Content $deepContent
New-Text -Path (Join-Path $data 'Documents\deep-duplicate-copy.bin') -Content $deepContent

$unicodeContent = 'Unicode content: café, résumé, naïve, Москва, 東京. ' * 100
New-Text -Path (Join-Path $data 'Documents\Notes\Café-résumé.txt') -Content $unicodeContent
New-Text -Path (Join-Path $data 'Archive\Unicode\Café-résumé (copy).txt') -Content $unicodeContent

$longName = 'long-file-name-with-many-words-and-a-date-2026-11-29-final-v2-copy-of-report.txt'
$longContent = 'Long-named duplicate content. ' * 500
New-Text -Path (Join-Path $data ("Documents\Reports\" + $longName)) -Content $longContent
New-Text -Path (Join-Path $data ("Downloads\" + $longName + '.bak')) -Content $longContent

$sameSizeDifferentA = New-Object byte[] 4096
$sameSizeDifferentB = New-Object byte[] 4096
(New-Object System.Random(1)).NextBytes($sameSizeDifferentA)
(New-Object System.Random(2)).NextBytes($sameSizeDifferentB)
New-Item -ItemType Directory -Force -Path (Join-Path $data 'Controls') | Out-Null
[IO.File]::WriteAllBytes((Join-Path $data 'Controls\same-size-different-a.bin'), $sameSizeDifferentA)
[IO.File]::WriteAllBytes((Join-Path $data 'Controls\same-size-different-b.bin'), $sameSizeDifferentB)

# Extension case variants with identical content
$caseContent = 'Same content, different extension case. ' * 100
New-Text -Path (Join-Path $data 'Documents\case-variant.txt') -Content $caseContent
New-Text -Path (Join-Path $data 'Documents\case-variant.TXT') -Content $caseContent

# Empty files
foreach ($p in @(
    'Empty\empty.txt',
    'Empty\empty.json',
    'Temp\placeholder.tmp',
    'Documents\Notes\.hidden-empty'
)) { New-Text -Path (Join-Path $data $p) -Content '' }

# --- Unique files ---

for ($i = 0; $i -lt 60; $i++) {
    $size = (New-Object System.Random(1000 + $i)).Next(100, 5000)
    New-RandomBytesFile -Path (Join-Path $data ("Unique\random-unique-{0:D3}.bin" -f $i)) -Size $size -Seed (2000 + $i)
}

$uniqueTexts = @(
    'Unique note one.',
    'Unique note two with more text.',
    'A completely different document.'
)
for ($i = 0; $i -lt $uniqueTexts.Count; $i++) {
    New-Text -Path (Join-Path $data ("Documents\Notes\unique-note-{0}.txt" -f $i)) -Content ($uniqueTexts[$i] * 10)
}

# --- Mixed small files in a "Downloads" style folder ---
for ($i = 0; $i -lt 25; $i++) {
    $content = "Downloaded file $i`n" + ('x' * (New-Object System.Random(3000 + $i)).Next(50, 500))
    New-Text -Path (Join-Path $data ("Downloads\download-{0:D2}.txt" -f $i)) -Content $content
}

# Summary
$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host "Created $($files.Count) files, $([Math]::Round($bytes/1MB,2)) MB under $data"