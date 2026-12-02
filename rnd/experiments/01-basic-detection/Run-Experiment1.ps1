# Experiment 1 - exact duplicate detection
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Common.ps1'

$base = 'C:\Dedup-Development\experiments\01-basic-detection'
$data = Join-Path $base 'data'
$cache = Join-Path $base 'cache'
$results = 'C:\Dedup-Development\results'

if (Test-Path -LiteralPath $data) { throw "Refusing to overwrite existing generated corpus: $data" }
if (Test-Path -LiteralPath (Join-Path $exp 'raw')) { throw "Refusing to overwrite existing raw evidence: $(Join-Path $exp 'raw')" }
New-Item -ItemType Directory -Force -Path $data | Out-Null

# Two identical text files, different names and folders
$text = "Dedup validation corpus`r`nLine 2: the quick brown fox jumps over the lazy dog.`r`nLine 3: 0123456789`r`n"
New-TextFile -Path (Join-Path $data 'text\quarterly-report.txt') -Content $text
New-TextFile -Path (Join-Path $data 'text\renamed-report-copy.txt') -Content $text

# Two identical PDFs (byte-identical, minimal PDF 1.4 object graph)
$pdf = @"
%PDF-1.4
1 0 obj
<< /Type /Catalog /Pages 2 0 R >>
endobj
2 0 obj
<< /Type /Pages /Kids [3 0 R] /Count 1 >>
endobj
3 0 obj
<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>
endobj
4 0 obj
<< /Length 44 >>
stream
BT /F1 12 Tf 20 100 Td (Dedup test) Tj ET
endstream
endobj
trailer
<< /Root 1 0 R >>
%%EOF
"@
New-TextFile -Path (Join-Path $data 'pdfs\manual.pdf') -Content $pdf
New-TextFile -Path (Join-Path $data 'pdfs\manual-renamed.pdf') -Content $pdf

# Two identical PNGs (same valid 1x1 transparent PNG bytes)
$pngB64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=='
$pngBytes = [Convert]::FromBase64String($pngB64)
New-Item -ItemType Directory -Force -Path (Join-Path $data 'images') | Out-Null
[IO.File]::WriteAllBytes((Join-Path $data 'images\pixel.png'), $pngBytes)
[IO.File]::WriteAllBytes((Join-Path $data 'images\pixel-renamed.png'), $pngBytes)

# Three copies of the same 64 KiB payload in three different folders
$shared = Join-Path $data 'multi\_seed.dat'
New-RandomFile -Path $shared -Size 65536 -Seed 4242
Copy-TestFile -Source $shared -Destination (Join-Path $data 'multi\folder-a\shared.dat')
Copy-TestFile -Source $shared -Destination (Join-Path $data 'multi\folder-b\shared.dat')
Copy-TestFile -Source $shared -Destination (Join-Path $data 'multi\folder-c\shared.dat')
Remove-Item -LiteralPath $shared -Force

# Negative controls: unique files that must not appear in any group
New-TextFile -Path (Join-Path $data 'unique\notes.txt') -Content 'This file has no duplicate.'
New-RandomFile -Path (Join-Path $data 'unique\other.bin') -Size 65536 -Seed 9999

$allFiles = @(Get-ChildItem -LiteralPath $data -Recurse -File)
$totalBytes = ($allFiles | Measure-Object -Property Length -Sum).Sum

$scan = Invoke-CzkawkaScan `
    -Directories $data `
    -OutJson (Join-Path $results 'exp01-duplicates.json') `
    -CacheDir $cache `
    -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-f',(Join-Path $results 'exp01-human.txt')) `
    -Label 'exp01-exact-duplicates' `
    -SampleMs 20
Write-Host "[exp01] scan returned"

$groups = @(Get-CzkawkaGroups -JsonPath $scan.json_path)
Write-Host "[exp01] groups=$($groups.Count)"

# Expected sets, compared case-insensitively because Czkawka lowercases JSON paths.
$expected = @(
    @('text\quarterly-report.txt','text\renamed-report-copy.txt'),
    @('pdfs\manual.pdf','pdfs\manual-renamed.pdf'),
    @('images\pixel.png','images\pixel-renamed.png'),
    @('multi\folder-a\shared.dat','multi\folder-b\shared.dat','multi\folder-c\shared.dat')
)

$checks = @()
foreach ($exp in $expected) {
    Write-Host "[exp01] checking $($exp -join ', ')"
    $expFull = @($exp | ForEach-Object { (Join-Path $data $_).ToLowerInvariant() })
    $match = @($groups | Where-Object {
        $actual = @($_.files | ForEach-Object { $_.path.ToLowerInvariant() })
        ($actual.Count -eq $expFull.Count) -and
        (@($expFull | Where-Object { $actual -notcontains $_ }).Count -eq 0) -and
        (@($actual | Where-Object { $expFull -notcontains $_ }).Count -eq 0)
    })
    $hashUniform = $false
    if ($match.Count -gt 0) {
        $hashUniform = (@($match[0].files | Select-Object -ExpandProperty hash -Unique).Count -eq 1)
    }
    $checks += [pscustomobject]@{
        expected_set = ($exp -join ' | ')
        found        = ($match.Count -gt 0)
        group_count  = $match.Count
        hash_uniform = $hashUniform
    }
    Write-Host "[exp01] checked"
}
Write-Host "[exp01] checks done"

$groupedPaths = @($groups | ForEach-Object { $_.files } | ForEach-Object { $_.path.ToLowerInvariant() })
Write-Host "[exp01] groupedPaths=$($groupedPaths.Count)"
$uniquePaths = @($allFiles | Where-Object { $_.FullName -match '\\unique\\' } | ForEach-Object { $_.FullName.ToLowerInvariant() })
Write-Host "[exp01] uniquePaths=$($uniquePaths.Count)"
$falsePositives = @($uniquePaths | Where-Object { $groupedPaths -contains $_ })
Write-Host "[exp01] falsePositives=$($falsePositives.Count)"

$summary = [pscustomobject]@{
    experiment        = '01-basic-detection'
    data_root         = $data
    file_count        = $allFiles.Count
    total_bytes       = [int64]$totalBytes
    scan              = $scan
    group_count       = $groups.Count
    groups            = $groups
    checks            = $checks
    all_expected_found = (@($checks | Where-Object { -not $_.found }).Count -eq 0)
    false_positive_count = $falsePositives.Count
    false_positive_paths = $falsePositives
    absolute_paths    = (@($groupedPaths | Where-Object { -not [IO.Path]::IsPathRooted($_) }).Count -eq 0)
    all_hashes_present = (@($groups | ForEach-Object { $_.files } | Where-Object { [string]::IsNullOrWhiteSpace($_.hash) }).Count -eq 0)
}
Write-Host "[exp01] summary built"
Save-ObjectJson -InputObject $summary -Path (Join-Path $results 'exp01-summary.json')
Write-Host "[exp01] summary saved"
Save-ObjectJson -InputObject $scan -Path (Join-Path $results 'exp01-measurement.json')

$summary | Select-Object experiment,file_count,total_bytes,group_count,all_expected_found,false_positive_count,absolute_paths,all_hashes_present | Format-List
$checks | Format-Table -AutoSize
Format-GroupsTable -Groups $groups | Format-Table -Wrap
