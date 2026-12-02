# Experiment 02 - False positives: same name, same size, different content; empty files; different extensions
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp  = Join-Path $script:ExpRoot '02-false-positive-testing'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

New-TextFile -Path (Join-Path $data 'fpo\dir-a\report.txt') -Content 'AAAA false positive candidate one'
New-TextFile -Path (Join-Path $data 'fpo\dir-b\report.txt') -Content 'BBBB false positive candidate two'
New-TextFile -Path (Join-Path $data 'fpo\dir-c\notes.txt')    -Content 'C999 false positive candidate three'
New-TextFile -Path (Join-Path $data 'fpo\dir-c\notes.MD')     -Content 'C888 false positive candidate threeb'

New-RandomFile -Path (Join-Path $data 'ext\dup.bin') -Size 4096 -Seed 31337
Copy-Item -LiteralPath (Join-Path $data 'ext\dup.bin') -Destination (Join-Path $data 'ext\same-content.txt') -Force
Copy-Item -LiteralPath (Join-Path $data 'ext\dup.bin') -Destination (Join-Path $data 'ext\same-content.json') -Force

New-TextFile -Path (Join-Path $data 'emp\empty.txt') -Content ''
New-TextFile -Path (Join-Path $data 'emp\empty.json') -Content ''

New-RandomFile -Path (Join-Path $data 'fp-only\unique.bin') -Size 4096 -Seed 555

$stats = Get-TreeStats -Path $data
Write-Host "MARK:stats done files=$($stats.files)"

$json1 = Join-Path $out 'exp02-full.json'
$txt1  = Join-Path $out 'exp02-full.txt'
Write-Host "MARK:before-invoke"
$s1 = Invoke-Czkawka -Directories @($data) -OutJson $json1 -OutText $txt1 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp02-full-range' -SampleMs 20 -LogLevel 'warn'
Write-Host "MARK:after-invoke"
Add-CommandRecord -ExperimentDir $exp -Command $s1.command -ExitCode $s1.exit_code -Seconds $s1.wall_seconds
Write-Host "MARK:after-commandrecord"
$groups = @(Get-CzkawkaGroups -JsonPath $json1)
Write-Host "MARK:after-groups count=$($groups.Count)"
$byPath = @{}
foreach ($g in $groups) { foreach ($f in @($g.files)) { $byPath[[string]$f.path] = $g } }
Write-Host "MARK:after-bypath keys=$($byPath.Count)"

$fp = @()
foreach ($p in @(
    (Join-Path $data 'fpo\dir-a\report.txt'),
    (Join-Path $data 'fpo\dir-b\report.txt'),
    (Join-Path $data 'fpo\dir-c\notes.txt'),
    (Join-Path $data 'fpo\dir-c\notes.MD'),
    (Join-Path $data 'fp-only\unique.bin')
)) { if ($byPath.ContainsKey($p)) { $fp += $p } }
Write-Host "MARK:after-fp count=$($fp.Count)"

$dupByExt = @()
foreach ($p in @((Join-Path $data 'ext\same-content.txt'),(Join-Path $data 'ext\same-content.json'))) { if ($byPath.ContainsKey($p)) { $dupByExt += $p } }
$emptyInDup = @($groups | Where-Object { @($_.files | ForEach-Object { $_.path }) -match '\\emp\\' })
Write-Host "MARK:after-empty"

$results = [pscustomobject]@{
    experiment = '02-false-positive-testing'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes }
    scans = [pscustomobject]@{
        full_range_min1 = [pscustomobject]@{
            exit_code = $s1.exit_code; wall_seconds = $s1.wall_seconds; cpu_seconds = $s1.cpu_seconds
            cpu_percent_of_all = $s1.cpu_percent_of_all; peak_ram_mb = $s1.peak_working_set_mb
            read_mb = $s1.read_mb; read_mbps = $s1.read_mbps; stderr_full_bytes = $s1.stderr_full_bytes
        }
    }
    groups_found = $groups.Count
    false_positive_paths = @($fp)
    false_positive_count = $fp.Count
    content_based_cross_ext_duplicates_found = (@($dupByExt | Where-Object { $byPath.ContainsKey($_) }).Count -gt 0)
    empty_file_groups = @($emptyInDup)
    all_controls_correctly_excluded = (@($fp | Where-Object { $_ -match 'unique|notes' }).Count -eq 0)
}
Write-Host "MARK:before-save-results"
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')
Write-Host "MARK:after-save-results"
Write-Host "MARK:after-save-results"

$metrics = [pscustomobject]@{
    experiment = '02-false-positive-testing'
    host = Get-HostFacts
    measurements = @([pscustomobject]@{ scan='full_range_min1'; wall_s=$s1.wall_seconds; cpu_s=$s1.cpu_seconds; cpu_pct=$s1.cpu_percent_of_all; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; read_mbps=$s1.read_mbps; exit=$s1.exit_code })
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')
Write-Host "MARK:after-save-metrics"
Write-Host "MARK:after-save-metrics"

$fp | Format-Table -AutoSize
"groups=$($groups.Count) falsePositives=$($fp.Count) crossExtDup=$(@($dupByExt | Where-Object {$byPath.ContainsKey($_)}).Count) emptyGroups=$($emptyInDup.Count)"
Write-Host "MARK:END"
