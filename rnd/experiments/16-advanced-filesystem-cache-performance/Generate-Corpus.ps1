# Generate advanced filesystem, cache, performance, and permission probe corpus.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\16-advanced-filesystem-cache-performance'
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

function CPoints {
    param([int[]]$Codes)
    return -join ($Codes | ForEach-Object { [char]::ConvertFromUtf32($_) })
}

# =========================
# A. Filesystem edge cases
# =========================
$fsRoot = Join-Path $data 'FilesystemEdges'

# Hard links
$hlDir = Join-Path $fsRoot 'HardLinks'
New-Item -ItemType Directory -Force -Path $hlDir | Out-Null
$hlContent = 'HARD LINK SHARED CONTENT ' * 100
New-Text -Path (Join-Path $hlDir 'source.txt') -Content $hlContent
& fsutil hardlink create (Join-Path $hlDir 'hardlink-copy.txt') (Join-Path $hlDir 'source.txt') 2>&1 | Out-Null

# Junction
$jDir = Join-Path $fsRoot 'Junctions'
$targetDir = Join-Path $jDir 'target'
New-Item -ItemType Directory -Force -Path $targetDir | Out-Null
New-Text -Path (Join-Path $targetDir 'junction-file.txt') -Content 'JUNCTION TARGET CONTENT'
cmd /c "mklink /J `"$jDir\junction`" `"$targetDir`"" 2>&1 | Out-Null

# Sparse file
$sparseDir = Join-Path $fsRoot 'Sparse'
New-Item -ItemType Directory -Force -Path $sparseDir | Out-Null
$sparsePath = Join-Path $sparseDir 'sparse-1mb.bin'
& fsutil file createnew $sparsePath 1048576 2>&1 | Out-Null
& fsutil sparse setflag $sparsePath 2>&1 | Out-Null
$fs = [IO.File]::Open($sparsePath, [IO.FileMode]::Open, [IO.FileAccess]::Write)
$fs.Seek(500000, [IO.SeekOrigin]::Begin) | Out-Null
$bytes = New-Object byte[] 1000
(New-Object System.Random(5)).NextBytes($bytes)
$fs.Write($bytes, 0, $bytes.Length)
$fs.Dispose()

# ADS
$adsDir = Join-Path $fsRoot 'ADS'
New-Item -ItemType Directory -Force -Path $adsDir | Out-Null
$adsFile = Join-Path $adsDir 'file-with-ads.txt'
New-Text -Path $adsFile -Content 'MAIN STREAM CONTENT'
Set-Content -LiteralPath $adsFile -Value 'HIDDEN ADS CONTENT' -Stream 'hidden' -Encoding UTF8

# Attributes
$attrDir = Join-Path $fsRoot 'Attributes'
New-Item -ItemType Directory -Force -Path $attrDir | Out-Null
New-Text -Path (Join-Path $attrDir 'hidden.txt') -Content 'HIDDEN FILE'
New-Text -Path (Join-Path $attrDir 'system.txt') -Content 'SYSTEM FILE'
New-Text -Path (Join-Path $attrDir 'readonly.txt') -Content 'READONLY FILE'
attrib +H (Join-Path $attrDir 'hidden.txt') 2>&1 | Out-Null
attrib +S (Join-Path $attrDir 'system.txt') 2>&1 | Out-Null
attrib +R (Join-Path $attrDir 'readonly.txt') 2>&1 | Out-Null

# Unicode normalization variants
$uniDir = Join-Path $fsRoot 'UnicodeNorm'
New-Item -ItemType Directory -Force -Path $uniDir | Out-Null
$nfc = CPoints @(0x0063,0x0061,0x0066,0x00E9)      # café (composed)
$nfd = CPoints @(0x0063,0x0061,0x0066,0x0065,0x0301) # cafe + combining accent
New-Text -Path (Join-Path $uniDir ($nfc + '.txt')) -Content 'NFC NORMALIZED NAME'
New-Text -Path (Join-Path $uniDir ($nfd + '.txt')) -Content 'NFD NORMALIZED NAME'

# =========================
# B. Cache invalidation set
# =========================
$cacheRoot = Join-Path $data 'CacheInvalidation'
$cacheInitial = Join-Path $cacheRoot 'Initial'
New-Item -ItemType Directory -Force -Path $cacheInitial | Out-Null
for ($i = 0; $i -lt 25; $i++) {
    if ($i % 5 -eq 0) {
        $content = 'DUPLICATE CACHE CONTENT ' * 50
    } else {
        $content = "UNIQUE CACHE CONTENT $i " * 20
    }
    New-Text -Path (Join-Path $cacheInitial ("cache-file-{0:D2}.txt" -f $i)) -Content $content
}
# mutation script
$mutate = @'
# Mutates the CacheInvalidation corpus to test cache invalidation.
$base = 'C:\Dedup-Development\experiments\16-advanced-filesystem-cache-performance\data\CacheInvalidation\Initial'
# 1. modify content
Set-Content -LiteralPath (Join-Path $base 'cache-file-00.txt') -Value 'MODIFIED CONTENT' -Encoding UTF8
# 2. rename
Rename-Item -LiteralPath (Join-Path $base 'cache-file-01.txt') -NewName 'cache-file-01-renamed.txt'
# 3. move
Move-Item -LiteralPath (Join-Path $base 'cache-file-02.txt') -Destination (Join-Path $base 'moved-cache-file-02.txt')
# 4. delete
Remove-Item -LiteralPath (Join-Path $base 'cache-file-03.txt') -Force
# 5. add new duplicate of existing content
Copy-Item -LiteralPath (Join-Path $base 'cache-file-04.txt') -Destination (Join-Path $base 'cache-file-04-copy.txt') -Force
Write-Host 'Mutations applied.'
'@
New-Text -Path (Join-Path $cacheRoot 'Mutate-Cache.ps1') -Content $mutate
New-Text -Path (Join-Path $cacheRoot 'README.txt') -Content "Run Mutate-Cache.ps1 between scans to test cache invalidation."

# =========================
# C. Performance extremes
# =========================
$perfRoot = Join-Path $data 'Performance'

# Tiny files: 10000 unique + 1000 duplicate pairs
$tinyDir = Join-Path $perfRoot 'TinyFiles'
New-Item -ItemType Directory -Force -Path $tinyDir | Out-Null
for ($i = 0; $i -lt 10000; $i++) {
    $content = "TINY UNIQUE $i " + ('x' * 900)
    [IO.File]::WriteAllText((Join-Path $tinyDir ("tiny-unique-{0:D5}.txt" -f $i)), $content, (New-Object System.Text.UTF8Encoding($false)))
    if ($i % 2000 -eq 0) { Write-Host "tiny unique $i" }
}
$tinyDupContent = 'TINY DUPLICATE CONTENT ' * 40
for ($i = 0; $i -lt 1000; $i++) {
    [IO.File]::WriteAllText((Join-Path $tinyDir ("tiny-dup-{0:D4}-a.txt" -f $i)), $tinyDupContent, (New-Object System.Text.UTF8Encoding($false)))
    [IO.File]::WriteAllText((Join-Path $tinyDir ("tiny-dup-{0:D4}-b.txt" -f $i)), $tinyDupContent, (New-Object System.Text.UTF8Encoding($false)))
}

# Medium files
$medDir = Join-Path $perfRoot 'MediumFiles'
New-Item -ItemType Directory -Force -Path $medDir | Out-Null
for ($i = 0; $i -lt 100; $i++) {
    New-RandomBytesFile -Path (Join-Path $medDir ("medium-{0:D3}.bin" -f $i)) -Size 1048576 -Seed (5000 + $i)
}
$medDup = New-Object byte[] 1048576
(New-Object System.Random(9999)).NextBytes($medDup)
for ($i = 0; $i -lt 10; $i++) {
    [IO.File]::WriteAllBytes((Join-Path $medDir ("medium-dup-{0:D2}-a.bin" -f $i)), $medDup)
    [IO.File]::WriteAllBytes((Join-Path $medDir ("medium-dup-{0:D2}-b.bin" -f $i)), $medDup)
}

# Large files (100MB each, one duplicate pair)
$largeDir = Join-Path $perfRoot 'LargeFiles'
New-Item -ItemType Directory -Force -Path $largeDir | Out-Null
New-RandomBytesFile -Path (Join-Path $largeDir 'large-unique-1.bin') -Size 104857600 -Seed 111
New-RandomBytesFile -Path (Join-Path $largeDir 'large-unique-2.bin') -Size 104857600 -Seed 222
$largeDup = New-Object byte[] 104857600
# generate deterministically in chunks to avoid huge memory? 100MB array okay
(New-Object System.Random(333)).NextBytes($largeDup)
[IO.File]::WriteAllBytes((Join-Path $largeDir 'large-dup-a.bin'), $largeDup)
[IO.File]::WriteAllBytes((Join-Path $largeDir 'large-dup-b.bin'), $largeDup)

# Deep tree
$deepDir = Join-Path $perfRoot 'DeepTree'
$deep = $deepDir
for ($i = 1; $i -le 15; $i++) {
    $deep = Join-Path $deep ("deep-level-{0:D2}" -f $i)
    New-Item -ItemType Directory -Force -Path $deep | Out-Null
    New-Text -Path (Join-Path $deep ("deep-file-{0:D2}.txt" -f $i)) -Content ("DEEP TREE CONTENT LEVEL $i")
}

# Many duplicates of same content
$manyDir = Join-Path $perfRoot 'ManyDuplicates'
New-Item -ItemType Directory -Force -Path $manyDir | Out-Null
$manyContent = 'MANY DUPLICATES SAME CONTENT ' * 50
for ($i = 0; $i -lt 500; $i++) {
    New-Text -Path (Join-Path $manyDir ("many-dup-{0:D4}.txt" -f $i)) -Content $manyContent
}

# =========================
# D. Permission probes
# =========================
$permRoot = Join-Path $data 'PermissionProbes'

# Read-only
$roDir = Join-Path $permRoot 'ReadOnly'
New-Item -ItemType Directory -Force -Path $roDir | Out-Null
for ($i = 0; $i -lt 10; $i++) {
    $p = Join-Path $roDir ("readonly-{0}.txt" -f $i)
    New-Text -Path $p -Content "READONLY CONTENT $i"
    attrib +R $p 2>&1 | Out-Null
}

# Hidden + System
$hsDir = Join-Path $permRoot 'HiddenSystem'
New-Item -ItemType Directory -Force -Path $hsDir | Out-Null
for ($i = 0; $i -lt 10; $i++) {
    $p = Join-Path $hsDir ("hidden-system-{0}.txt" -f $i)
    New-Text -Path $p -Content "HIDDEN SYSTEM CONTENT $i"
    attrib +H +S $p 2>&1 | Out-Null
}

# Locked file probe script
$lockDir = Join-Path $permRoot 'Locked'
New-Item -ItemType Directory -Force -Path $lockDir | Out-Null
$lockFile = Join-Path $lockDir 'locked-file.txt'
New-Text -Path $lockFile -Content 'LOCKED FILE CONTENT'
$lockScript = @'
# Opens a file exclusively; keep running to test locked-file handling.
$path = 'C:\Dedup-Development\experiments\16-advanced-filesystem-cache-performance\data\PermissionProbes\Locked\locked-file.txt'
$fs = [IO.File]::Open($path, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
Write-Host "Locked $path ; press Ctrl+C to release"
while ($true) { Start-Sleep -Seconds 5 }
'@
New-Text -Path (Join-Path $lockDir 'Lock-File.ps1') -Content $lockScript

# Invalid names probe
$invalidDir = Join-Path $permRoot 'InvalidNames'
New-Item -ItemType Directory -Force -Path $invalidDir | Out-Null
$invalidLog = Join-Path $invalidDir 'invalid-names-log.txt'
$invalidAttempts = @('CON.txt','PRN.txt','AUX.txt','NUL.txt','COM1.txt','LPT1.txt','trailing-space .txt','trailing-dot.','name with / slash.txt','name with \ backslash.txt','name with : colon.txt','name with * star.txt','name with ? question.txt','name with " quote.txt','name with < gt.txt','name with > lt.txt','name with | pipe.txt')
$invalidResults = @()
foreach ($n in $invalidAttempts) {
    $p = Join-Path $invalidDir $n
    try {
        New-Text -Path $p -Content 'INVALID NAME TEST'
        $invalidResults += "CREATED: $n"
    } catch {
        $invalidResults += "FAILED: $n :: $($_.Exception.Message)"
    }
}
New-Text -Path $invalidLog -Content ($invalidResults -join "`r`n")

# Inaccessible folder probe (best effort)
$inaccDir = Join-Path $permRoot 'Inaccessible'
New-Item -ItemType Directory -Force -Path $inaccDir | Out-Null
New-Text -Path (Join-Path $inaccDir 'hidden-file.txt') -Content 'INACCESSIBLE FOLDER CONTENT'
$icaclsResult = & icacls $inaccDir /deny "$env:USERNAME`:R" 2>&1 | Out-String
New-Text -Path (Join-Path $inaccDir 'icacls-result.txt') -Content $icaclsResult

# Summary
$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File -ErrorAction SilentlyContinue)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
    free_space_note = 'Large files included; ensure enough free space'
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host ("Created " + $files.Count + " files, " + [Math]::Round($bytes/1MB,2) + " MB under " + $data)