# Generate synthetic edge-case filename/extension corpus.
# Covers deep nesting, long names, weird names, common/unsupported/wrong extensions.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\13-edge-case-filenames-and-extensions'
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

# --- Deeply nested path ---
$deep = $data
for ($i = 1; $i -le 12; $i++) {
    $deep = Join-Path $deep ("level-{0:D2}-nested-folder" -f $i)
}
New-Item -ItemType Directory -Force -Path $deep | Out-Null
$deepContent = 'DEEP NESTED DUPLICATE CONTENT ' * 300
New-Text -Path (Join-Path $deep 'deep-file.txt') -Content $deepContent
New-Text -Path (Join-Path $data 'shallow-duplicate-of-deep.txt') -Content $deepContent

# --- Very long file names ---
$longBase = 'a' * 180
$longContent = 'LONG NAME DUPLICATE CONTENT ' * 200
New-Text -Path (Join-Path $data ($longBase + '.txt')) -Content $longContent
New-Text -Path (Join-Path $data ($longBase + ' (copy).txt')) -Content $longContent

$longFolder = Join-Path $data ('L' * 90 + '-folder')
New-Item -ItemType Directory -Force -Path $longFolder | Out-Null
New-Text -Path (Join-Path $longFolder ('B' * 120 + '.dat')) -Content 'long folder + long file content'

# --- Weird / hard names ---
$weirdDir = Join-Path $data 'Weird Names !@#$%^&()[]{};,'
New-Item -ItemType Directory -Force -Path $weirdDir | Out-Null
$weirdContent = 'WEIRD NAME DUPLICATE ' * 100
$uniSuffix = [char]0x00E9 + [char]0x03C0
$weirdNames = @(
    'file with spaces.txt',
    'file (1) [2] {3}.txt',
    ('unicode-cafe-' + $uniSuffix + '.txt'),
    'dots...and...more...txt',
    'no-extension-file',
    '.hidden-file',
    'trailing spaces not allowed here.txt',
    'percent%20encoded%name.txt',
    "quote'and`$dollar.txt",
    'brackets[[nested]]name.txt'
)
foreach ($n in $weirdNames) {
    try { New-Text -Path (Join-Path $weirdDir $n) -Content ($weirdContent + $n) } catch { Write-Host "Skipped invalid name: $n :: $($_.Exception.Message)" }
}
$uniName = 'unicode-cafe-' + $uniSuffix + '.txt'
$uniCopyName = 'unicode-cafe-' + $uniSuffix + ' (copy).txt'
New-Text -Path (Join-Path $weirdDir $uniCopyName) -Content ($weirdContent + $uniName)

# --- Common extensions ---
$commonExts = @('txt','pdf','jpg','jpeg','png','gif','bmp','mp4','avi','mov','mkv','zip','rar','7z','tar','gz','exe','msi','doc','docx','xls','xlsx','csv','json','xml','html','htm','css','js','ts','go','py','java','c','cpp','h','md','log','rtf','svg','ico','wav','mp3','flac')
$commonContent = 'COMMON EXTENSION CONTENT ' * 50
foreach ($ext in $commonExts) {
    New-Text -Path (Join-Path $data ("Extensions\Common\file.$ext")) -Content ($commonContent + $ext)
}
foreach ($ext in @('pdf','jpg','zip','exe','docx')) {
    New-Text -Path (Join-Path $data ("Extensions\Common\file-copy.$ext")) -Content ($commonContent + $ext)
}

# --- Unsupported / unusual extensions ---
$oddExts = @('xyz','foo','bar','zzz','tmp','bak','old','orig','part','crdownload','download','tmp2','data','bin2','qz','noext','weirdext','abcd','zzzz','foobar')
$oddContent = 'ODD EXTENSION CONTENT ' * 50
foreach ($ext in $oddExts) {
    New-Text -Path (Join-Path $data ("Extensions\Unsupported\file.$ext")) -Content ($oddContent + $ext)
}

# --- Wrong type: text content with binary-ish extensions and binary content with text extensions ---
New-Text -Path (Join-Path $data 'WrongType\readme.exe') -Content 'This is plain text but named .exe'
New-Text -Path (Join-Path $data 'WrongType\image.txt') -Content 'This is plain text but named .txt (okay)'
New-RandomBytesFile -Path (Join-Path $data 'WrongType\binary-data.txt') -Size 65536 -Seed 42
New-RandomBytesFile -Path (Join-Path $data 'WrongType\binary-data.bin') -Size 65536 -Seed 42
New-Text -Path (Join-Path $data 'WrongType\readme (copy).exe') -Content 'This is plain text but named .exe'

# --- No extension files ---
for ($i = 0; $i -lt 10; $i++) {
    New-Text -Path (Join-Path $data ("NoExt\file-without-extension-{0}" -f $i)) -Content ("NO EXT CONTENT $i " * 20)
}
New-Text -Path (Join-Path $data 'NoExt\file-without-extension-0 (copy)') -Content ("NO EXT CONTENT 0 " * 20)

# --- Duplicate content across different extensions ---
$crossExtContent = 'CROSS EXTENSION DUPLICATE CONTENT ' * 100
New-Text -Path (Join-Path $data 'CrossExt\duplicate.txt') -Content $crossExtContent
New-Text -Path (Join-Path $data 'CrossExt\duplicate.pdf') -Content $crossExtContent
New-Text -Path (Join-Path $data 'CrossExt\duplicate.jpg') -Content $crossExtContent
New-Text -Path (Join-Path $data 'CrossExt\duplicate.exe') -Content $crossExtContent

# --- Empty files with various extensions ---
foreach ($ext in @('txt','pdf','jpg','zip','exe','bin','csv','json','xml','mp4')) {
    New-Text -Path (Join-Path $data ("EmptyExt\empty.$ext")) -Content ''
}

# --- Multiple dots ---
New-Text -Path (Join-Path $data 'Dots\archive.tar.gz') -Content 'double extension content'
New-Text -Path (Join-Path $data 'Dots\archive.tar.gz.bak') -Content 'double extension content'
New-Text -Path (Join-Path $data 'Dots\file.name.with.many.dots.txt') -Content 'many dots'

# --- Very long paths (above typical 260 total path length) ---
$longPathContent = 'LONG PATH DUPLICATE CONTENT ' * 100
$lp = Join-Path $data 'LongPaths'
for ($i = 1; $i -le 6; $i++) {
    $lp = Join-Path $lp ('very-long-folder-name-segment-number-{0:D2}-' -f $i + ('x' * 45))
}
New-Item -ItemType Directory -Force -Path $lp | Out-Null
$longFileName = ('y' * 120) + '.txt'
New-Text -Path (Join-Path $lp $longFileName) -Content $longPathContent
# duplicate of long-path content in a normal path
New-Text -Path (Join-Path $data 'LongPaths\long-path-content-duplicate.txt') -Content $longPathContent
# another long path with spaces and mixed chars
$lp2 = Join-Path $data 'Long Paths With Spaces'
for ($i = 1; $i -le 5; $i++) {
    $lp2 = Join-Path $lp2 ('segment with spaces and symbols !@#-' + ('z' * 35) + ('-' + $i))
}
New-Item -ItemType Directory -Force -Path $lp2 | Out-Null
New-Text -Path (Join-Path $lp2 ('long file name with spaces and (copy).txt')) -Content 'LONG PATH SPACES CONTENT'

# Summary
$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host ("Created " + $files.Count + " files, " + [Math]::Round($bytes/1MB,2) + " MB under " + $data)