# Generate synthetic corpus with multi-language names, corrupted/unsupported/broken files,
# wrong file types, and extensionless files.

$ErrorActionPreference = 'Stop'
$root = 'C:\Dedup-Development\experiments\15-multilang-corrupted-unsupported'
$data = Join-Path $root 'data'

if (Test-Path -LiteralPath $data) { throw "Corpus already exists; refusing to overwrite: $data" }
New-Item -ItemType Directory -Force -Path $data | Out-Null

function CPoints {
    param([int[]]$Codes)
    return -join ($Codes | ForEach-Object { [char]::ConvertFromUtf32($_) })
}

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

# Language definitions: Tag, native word for "document/report"
$langs = @(
    @{ Tag='English'; Word=(CPoints @(0x0052,0x0065,0x0070,0x006F,0x0072,0x0074)) },
    @{ Tag='French'; Word=(CPoints @(0x0052,0x0061,0x0070,0x0070,0x006F,0x0072,0x0074)) },
    @{ Tag='Spanish'; Word=(CPoints @(0x0049,0x006E,0x0066,0x006F,0x0072,0x006D,0x0065)) },
    @{ Tag='German'; Word=(CPoints @(0x0042,0x0065,0x0072,0x0069,0x0063,0x0068,0x0074)) },
    @{ Tag='Italian'; Word=(CPoints @(0x0052,0x0065,0x006C,0x0061,0x007A,0x0069,0x006F,0x006E,0x0065)) },
    @{ Tag='Portuguese'; Word=(CPoints @(0x0052,0x0065,0x006C,0x0061,0x0074,0x006F,0x0072,0x0069,0x006F)) },
    @{ Tag='Russian'; Word=(CPoints @(0x041E,0x0442,0x0447,0x0435,0x0442)) },
    @{ Tag='Greek'; Word=(CPoints @(0x0391,0x03BD,0x03B1,0x03C6,0x03BF,0x03C1,0x03AC)) },
    @{ Tag='Arabic'; Word=(CPoints @(0x062A,0x0642,0x0631,0x064A,0x0631)) },
    @{ Tag='Hebrew'; Word=(CPoints @(0x05D3,0x05D5,0x05D7)) },
    @{ Tag='Hindi'; Word=(CPoints @(0x0930,0x093F,0x092A,0x094B,0x0930,0x094D,0x091F)) },
    @{ Tag='Bengali'; Word=(CPoints @(0x09B0,0x09BF,0x09AA,0x09CB,0x09B0,0x09CD,0x099F)) },
    @{ Tag='Tamil'; Word=(CPoints @(0x0B85,0x0BB1,0x0BBF,0x0B95,0x0BCD,0x0B95,0x0BC8)) },
    @{ Tag='Telugu'; Word=(CPoints @(0x0C28,0x0C3F,0x0C35,0x0C47,0x0C26,0x0C3F,0x0C15)) },
    @{ Tag='Gujarati'; Word=(CPoints @(0x0A85,0x0AB9,0x0AB5,0x0ABE,0x0AB2)) },
    @{ Tag='Kannada'; Word=(CPoints @(0x0CB5,0x0CB0,0x0CA6,0x0CBF)) },
    @{ Tag='Malayalam'; Word=(CPoints @(0x0D31,0x0D3F,0x0D2A,0x0D4B,0x0D30,0x0D4D,0x0D1F)) },
    @{ Tag='Punjabi'; Word=(CPoints @(0x0A30,0x0A3F,0x0A2A,0x0A4B,0x0A30,0x0A4D,0x0A1F)) },
    @{ Tag='Thai'; Word=(CPoints @(0x0E23,0x0E32,0x0E22,0x0E07,0x0E32,0x0E19)) },
    @{ Tag='ChineseSimplified'; Word=(CPoints @(0x62A5,0x544A)) },
    @{ Tag='ChineseTraditional'; Word=(CPoints @(0x5831,0x544A)) },
    @{ Tag='Japanese'; Word=(CPoints @(0x30EC,0x30DD,0x30FC,0x30C8)) },
    @{ Tag='Korean'; Word=(CPoints @(0xBCF4,0xACE0,0xC11C)) },
    @{ Tag='Turkish'; Word=(CPoints @(0x0052,0x0061,0x0070,0x006F,0x0072)) },
    @{ Tag='Polish'; Word=(CPoints @(0x0052,0x0061,0x0070,0x006F,0x0072,0x0074)) },
    @{ Tag='Vietnamese'; Word=(CPoints @(0x0042,0x00E1,0x006F,0x0020,0x0063,0x00E1,0x006F)) }
)

$exts = @('txt','pdf','docx','xlsx','csv','json','xml','jpg','png','zip','bin','dat','tmp','log','md')

# 1. Multi-language files and folders
foreach ($l in $langs) {
    $folder = Join-Path $data ("Multilang\" + $l.Tag + " - " + $l.Word)
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    for ($i = 1; $i -le 4; $i++) {
        $ext = $exts[($i - 1) % $exts.Count]
        $name = $l.Word + " " + $i + "." + $ext
        $content = "MULTILANG CONTENT`nLanguage: " + $l.Tag + "`nNative: " + $l.Word + "`nIndex: $i`n"
        New-Text -Path (Join-Path $folder $name) -Content $content
    }
    # file without extension
    New-Text -Path (Join-Path $folder ($l.Word + " no extension")) -Content ("NO EXT " + $l.Tag)
}

# Mixed-language folder name
$mixedName = -join ($langs | ForEach-Object { $_.Word }) 
$mixedFolder = Join-Path $data ("Multilang\MixedLanguages-" + $mixedName.Substring(0, [Math]::Min(80, $mixedName.Length)))
New-Item -ItemType Directory -Force -Path $mixedFolder | Out-Null
for ($i = 1; $i -le 5; $i++) {
    New-Text -Path (Join-Path $mixedFolder ("mixed-$i.txt")) -Content "MIXED LANGUAGE FOLDER CONTENT $i"
}

# 2. Unsupported / broken files
$unsupportedDir = Join-Path $data 'Unsupported'
New-Item -ItemType Directory -Force -Path $unsupportedDir | Out-Null
$oddExts = @('xyz','foo','bar','zzz','tmp','bak','old','orig','part','crdownload','download','tmp2','data','bin2','qz','noext','weirdext','abcd','zzzz','foobar','partial','lock','swp')
foreach ($ext in $oddExts) {
    New-Text -Path (Join-Path $unsupportedDir ("unsupported-file.$ext")) -Content ("UNSUPPORTED EXT CONTENT " + $ext)
    New-RandomBytesFile -Path (Join-Path $unsupportedDir ("random-bytes.$ext")) -Size 4096 -Seed 100
}

# 3. Corrupted files
$corruptDir = Join-Path $data 'Corrupted'
New-Item -ItemType Directory -Force -Path $corruptDir | Out-Null
# empty
New-Text -Path (Join-Path $corruptDir 'empty.txt') -Content ''
# invalid UTF-8 bytes
$badBytes = New-Object byte[] 256
for ($i = 0; $i -lt $badBytes.Length; $i++) { $badBytes[$i] = [byte](($i * 37 + 13) % 256) }
[IO.File]::WriteAllBytes((Join-Path $corruptDir 'invalid-utf8.txt'), $badBytes)
# truncated text
$trunc = 'TRUNCATED CONTENT ' * 100
[IO.File]::WriteAllText((Join-Path $corruptDir 'truncated.txt'), $trunc.Substring(0, 50), (New-Object System.Text.UTF8Encoding($false)))
# random bytes with common extensions
foreach ($ext in @('pdf','jpg','docx','xlsx','zip')) {
    New-RandomBytesFile -Path (Join-Path $corruptDir ("corrupted.$ext")) -Size 8192 -Seed 777
}

# 4. Wrong file types
$wrongDir = Join-Path $data 'WrongType'
New-Item -ItemType Directory -Force -Path $wrongDir | Out-Null
New-Text -Path (Join-Path $wrongDir 'text-named.exe') -Content 'This is plain text but named .exe'
New-Text -Path (Join-Path $wrongDir 'text-named.dll') -Content 'This is plain text but named .dll'
New-Text -Path (Join-Path $wrongDir 'text-named.jpg') -Content 'This is plain text but named .jpg'
New-RandomBytesFile -Path (Join-Path $wrongDir 'binary-named.txt') -Size 65536 -Seed 42
New-RandomBytesFile -Path (Join-Path $wrongDir 'binary-named.csv') -Size 65536 -Seed 42
New-RandomBytesFile -Path (Join-Path $wrongDir 'binary-named.json') -Size 65536 -Seed 42

# 5. Extensionless files
$noExtDir = Join-Path $data 'NoExtension'
New-Item -ItemType Directory -Force -Path $noExtDir | Out-Null
for ($i = 0; $i -lt 15; $i++) {
    New-Text -Path (Join-Path $noExtDir ("extensionless-file-{0}" -f $i)) -Content ("NO EXTENSION CONTENT $i " * 20)
}
New-RandomBytesFile -Path (Join-Path $noExtDir 'binary-extensionless') -Size 32768 -Seed 99

# 6. Duplicate corrupted/unsupported files
New-Text -Path (Join-Path $corruptDir 'empty (copy).txt') -Content ''
[IO.File]::WriteAllBytes((Join-Path $corruptDir 'invalid-utf8 (copy).txt'), $badBytes)

# Summary
$files = @(Get-ChildItem -LiteralPath $data -Recurse -Force -File)
$bytes = [int64](($files | Measure-Object -Property Length -Sum).Sum)
[pscustomobject]@{
    root = $data
    file_count = $files.Count
    total_bytes = $bytes
    total_mb = [Math]::Round($bytes / 1MB, 2)
    languages = $langs.Count
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'corpus-summary.json') -Encoding UTF8

Write-Host ("Created " + $files.Count + " files, " + [Math]::Round($bytes/1MB,2) + " MB under " + $data)