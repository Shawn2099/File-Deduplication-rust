# Experiment 01 - Basic detection: identical content, different names and locations
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp  = Join-Path $script:ExpRoot '01-basic-detection'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

# ---------- corpus ----------
# A. identical text, different names, different folders
$text = "Dedup validation corpus`r`nLine 2: the quick brown fox jumps over the lazy dog.`r`nLine 3: 0123456789`r`n"
New-TextFile -Path (Join-Path $data 'docs\alpha\Quarterly-Report.TXT') -Content $text
New-TextFile -Path (Join-Path $data 'docs\archive\renamed-report-copy.txt') -Content $text

# B. identical binary payload (64 KiB) in three separate locations
$seed = Join-Path $data '_seed.bin'
New-RandomFile -Path $seed -Size 65536 -Seed 4242
foreach ($d in 'multi\folder-a','multi\folder-b','nested\deep\level\folder-c') {
    New-Item -ItemType Directory -Force -Path (Join-Path $data $d) | Out-Null
    Copy-Item -LiteralPath $seed -Destination (Join-Path $data "$d\shared.dat") -Force
}
Remove-Item -LiteralPath $seed -Force

# C. identical PNG (1x1) under two names
$png = [Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==')
New-Item -ItemType Directory -Force -Path (Join-Path $data 'img') | Out-Null
[IO.File]::WriteAllBytes((Join-Path $data 'img\pixel.png'), $png)
[IO.File]::WriteAllBytes((Join-Path $data 'img\pixel-copy.PNG'), $png)

# D. identical 200 KiB file (above the 8 KiB default minimum)
New-RandomFile -Path (Join-Path $data 'big\report-2026.pdf') -Size 204800 -Seed 77
Copy-Item -LiteralPath (Join-Path $data 'big\report-2026.pdf') -Destination (Join-Path $data 'big\copy of report.pdf') -Force

# E. negative controls - must never be grouped
New-TextFile -Path (Join-Path $data 'unique\notes.txt') -Content 'This file has no duplicate anywhere.'
New-RandomFile -Path (Join-Path $data 'unique\other.bin') -Size 65536 -Seed 9999
New-RandomFile -Path (Join-Path $data 'unique\almost.bin') -Size 65536 -Seed 4243   # same size as shared.dat, different bytes

$stats = Get-TreeStats -Path $data

# ---------- scan 1: full-range, cache disabled, HASH ----------
$json1 = Join-Path $out 'exp01-full.json'
$txt1  = Join-Path $out 'exp01-full.txt'
$s1 = Invoke-Czkawka -Directories @($data) -OutJson $json1 -OutText $txt1 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp01-full-range' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s1.command -ExitCode $s1.exit_code -Seconds $s1.wall_seconds

# ---------- scan 2: defaults (min size 8192) to prove the default blind spot ----------
$json2 = Join-Path $out 'exp01-default-minsize.json'
$s2 = Invoke-Czkawka -Directories @($data) -OutJson $json2 -CacheDir $cache `
        -ExtraArgs @('-H','-N') -Label 'exp01-default-minsize' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s2.command -ExitCode $s2.exit_code -Seconds $s2.wall_seconds

# ---------- scan 3: exit code WITHOUT -W ----------
$json3 = Join-Path $out 'exp01-now.json'
$s3 = Invoke-Czkawka -Directories @($data) -OutJson $json3 -CacheDir '' `
        -ExtraArgs @('-m','1','-H','-N') -Label 'exp01-exitcode-without-W' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s3.command -ExitCode $s3.exit_code -Seconds $s3.wall_seconds -Note 'no -W: exit code when duplicates exist'

# ---------- evaluate ----------
$groups1 = @(Get-CzkawkaGroups -JsonPath $json1)
$groups2 = @(Get-CzkawkaGroups -JsonPath $json2)

function Test-GroupPresent {
    param($Groups, [string[]]$ExpectedRel)
    $want = @($ExpectedRel | ForEach-Object { ($data + '\' + $_).ToLowerInvariant() })
    @($Groups | Where-Object {
        $act = @($_.files | ForEach-Object { $_.path.ToLowerInvariant() })
        ($act.Count -eq $want.Count) -and (@($want | Where-Object { $act -notcontains $_ }).Count -eq 0) -and
        (@($act | Where-Object { $want -notcontains $_ }).Count -eq 0)
    }).Count -gt 0
}

$expect = [ordered]@{
    'text-pair'   = @('docs\alpha\Quarterly-Report.TXT','docs\archive\renamed-report-copy.txt')
    'binary-triple'= @('multi\folder-a\shared.dat','multi\folder-b\shared.dat','nested\deep\level\folder-c\shared.dat')
    'png-pair'    = @('img\pixel.png','img\pixel-copy.PNG')
    'pdf-pair'    = @('big\report-2026.pdf','big\copy of report.pdf')
}
$checks = @()
foreach ($k in $expect.Keys) {
    $checks += [pscustomobject]@{ case = $k; found = (Test-GroupPresent -Groups $groups1 -ExpectedRel $expect[$k]); group_size = $expect[$k].Count }
}

$groupedPaths = @($groups1 | ForEach-Object { $_.files } | ForEach-Object { $_.path.ToLowerInvariant() })
$controlPaths = @(Get-ChildItem (Join-Path $data 'unique') -File | ForEach-Object { $_.FullName.ToLowerInvariant() })
$falsePos = @($controlPaths | Where-Object { $groupedPaths -contains $_ })

$hashUniform = $true
foreach ($g in $groups1) { if (@($g.files | Select-Object -ExpandProperty hash -Unique).Count -ne 1) { $hashUniform = $false } }

# case preservation check: does the JSON keep the on-disk case?
$caseProbe = @($groups1 | ForEach-Object { $_.files } | Where-Object { $_.path -like '*quarterly-report*' } | Select-Object -First 1)
$casePreserved = if ($caseProbe) { $caseProbe.path -cmatch 'Quarterly-Report\.TXT' } else { $null }

# default-min-size blind spot
$smallDupeGrouped = (Test-GroupPresent -Groups $groups2 -ExpectedRel $expect['text-pair'])
$bigDupeGrouped   = (Test-GroupPresent -Groups $groups2 -ExpectedRel $expect['pdf-pair'])

$results = [pscustomobject]@{
    experiment = '01-basic-detection'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes }
    scans = [pscustomobject]@{
        full_range_min1      = $s1
        default_min_size     = $s2
        exit_code_without_W  = $s3
    }
    groups_found_full_range = $groups1.Count
    groups_found_default    = $groups2.Count
    group_detail            = $groups1
    expected_case_checks    = $checks
    all_expected_found      = (@($checks | Where-Object { -not $_.found }).Count -eq 0)
    false_positive_count    = $falsePos.Count
    false_positive_paths    = $falsePos
    hash_uniform_per_group  = $hashUniform
    json_paths_absolute     = (@($groupedPaths | Where-Object { -not [IO.Path]::IsPathRooted($_) }).Count -eq 0)
    json_preserves_filename_case = $casePreserved
    default_minsize_ignored_small_pair = (-not $smallDupeGrouped)
    default_minsize_found_large_pair   = $bigDupeGrouped
    exit_code_without_W = $s3.exit_code
    exit_code_with_W    = $s1.exit_code
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '01-basic-detection'
    host = Get-HostFacts
    measurements = @(
        [pscustomobject]@{ scan='full_range_min1'; wall_s=$s1.wall_seconds; cpu_s=$s1.cpu_seconds; cpu_pct=$s1.cpu_percent_of_all; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; read_mbps=$s1.read_mbps; exit=$s1.exit_code },
        [pscustomobject]@{ scan='default_min_size'; wall_s=$s2.wall_seconds; cpu_s=$s2.cpu_seconds; cpu_pct=$s2.cpu_percent_of_all; peak_ram_mb=$s2.peak_working_set_mb; read_mb=$s2.read_mb; read_mbps=$s2.read_mbps; exit=$s2.exit_code },
        [pscustomobject]@{ scan='exit_code_without_W'; wall_s=$s3.wall_seconds; cpu_s=$s3.cpu_seconds; cpu_pct=$s3.cpu_percent_of_all; peak_ram_mb=$s3.peak_working_set_mb; read_mb=$s3.read_mb; read_mbps=$s3.read_mbps; exit=$s3.exit_code }
    )
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

$checks | Format-Table -AutoSize
"groups(full)=$($groups1.Count) groups(default)=$($groups2.Count) falsePos=$($falsePos.Count) hashUniform=$hashUniform casePreserved=$casePreserved"
"default ignored small pair: $(-not $smallDupeGrouped) ; found large pair: $bigDupeGrouped ; exit(no -W)=$($s3.exit_code)"
