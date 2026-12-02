# Experiment 06 - Folders, recursion, overlapping paths, exclusions
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp = Join-Path $script:ExpRoot '06-recursive-and-exclusions'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

# nested structure
$shared = 'EXCLUSION TEST CONTENT ' * 50
$files = @(
    'root.txt',
    'a\dup.txt',
    'a\b\dup.txt',
    'a\b\c\dup.txt',
    'excluded_dir\should_not_appear.txt',
    'excluded_dir\nested\also_excluded.txt'
)
foreach ($rel in $files) {
    $p = Join-Path $data $rel
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $p) | Out-Null
    if ($rel -like 'excluded_dir*') {
        New-TextFile -Path $p -Content 'excluded content unique xyz'
    } else {
        New-TextFile -Path $p -Content $shared
    }
}
# a file in excluded by extension
New-TextFile -Path (Join-Path $data 'skip.tmp') -Content $shared
# a file in excluded by wildcard item
New-Item -ItemType Directory -Force -Path (Join-Path $data 'tmp') | Out-Null
New-TextFile -Path (Join-Path $data 'tmp\wildcard_excluded.txt') -Content $shared

$stats = Get-TreeStats -Path $data

# 1. recursive (default) full scan
$json1 = Join-Path $out 'exp06-recursive.json'
$s1 = Invoke-Czkawka -Directories @($data) -OutJson $json1 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp06-recursive' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s1.command -ExitCode $s1.exit_code -Seconds $s1.wall_seconds

# 2. non-recursive
$json2 = Join-Path $out 'exp06-nonrecursive.json'
$s2 = Invoke-Czkawka -Directories @($data) -OutJson $json2 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-R') -Label 'exp06-nonrecursive' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s2.command -ExitCode $s2.exit_code -Seconds $s2.wall_seconds

# 3. exclude directory via -e
$json3 = Join-Path $out 'exp06-excludedir.json'
$exDir = Join-Path $data 'excluded_dir'
$s3 = Invoke-Czkawka -Directories @($data) -OutJson $json3 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-e',$exDir) -Label 'exp06-excludedir' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s3.command -ExitCode $s3.exit_code -Seconds $s3.wall_seconds

# 4. exclude extension via -P
$json4 = Join-Path $out 'exp06-excl-ext.json'
$s4 = Invoke-Czkawka -Directories @($data) -OutJson $json4 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-P','tmp') -Label 'exp06-excl-ext' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s4.command -ExitCode $s4.exit_code -Seconds $s4.wall_seconds

# 5. exclude items via wildcard -E
$json5 = Join-Path $out 'exp06-wildcard.json'
$s5 = Invoke-Czkawka -Directories @($data) -OutJson $json5 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-E','*/tmp/*') -Label 'exp06-wildcard' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s5.command -ExitCode $s5.exit_code -Seconds $s5.wall_seconds

# 6. overlapping scan roots (parent + child)
$json6 = Join-Path $out 'exp06-overlap.json'
$s6 = Invoke-Czkawka -Directories @($data, (Join-Path $data 'a')) -OutJson $json6 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp06-overlap' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s6.command -ExitCode $s6.exit_code -Seconds $s6.wall_seconds

function PathsOf($json) { @((Get-CzkawkaGroups -JsonPath $json) | ForEach-Object { $_.files } | ForEach-Object { $_.path }) }

$g1 = @(Get-CzkawkaGroups -JsonPath $json1)
$excludedLeaked = @(PathsOf $json3 | Where-Object { $_ -match 'excluded_dir' })
$wildcardLeaked = @(PathsOf $json5 | Where-Object { $_ -match '\\tmp\\' })
$overlapDupCount = (PathsOf $json6 | Group-Object | Where-Object { $_.Count -gt 1 }).Count

$results = [pscustomobject]@{
    experiment = '06-recursive-and-exclusions'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes }
    scans = [pscustomobject]@{
        recursive = [pscustomobject]@{ exit_code=$s1.exit_code; wall_seconds=$s1.wall_seconds; groups_found=$g1.Count; files_in_groups=(PathsOf $json1).Count }
        nonrecursive = [pscustomobject]@{ exit_code=$s2.exit_code; wall_seconds=$s2.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json2).Count); files_in_groups=(PathsOf $json2).Count }
        excluded_dir = [pscustomobject]@{ exit_code=$s3.exit_code; wall_seconds=$s3.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json3).Count); excluded_path_leaked=$excludedLeaked.Count }
        excluded_ext = [pscustomobject]@{ exit_code=$s4.exit_code; wall_seconds=$s4.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json4).Count) }
        wildcard = [pscustomobject]@{ exit_code=$s5.exit_code; wall_seconds=$s5.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json5).Count); wildcard_path_leaked=$wildcardLeaked.Count }
        overlapping = [pscustomobject]@{ exit_code=$s6.exit_code; wall_seconds=$s6.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json6).Count) }
    }
    recursive_found_nested = ($g1.Count -gt 0)
    nonrecursive_only_toplevel = ((PathsOf $json2).Count -eq 0 -or (PathsOf $json2 | Where-Object { $_ -match '\\a\\' }).Count -eq 0)
    exclusion_effective = ($excludedLeaked.Count -eq 0)
    wildcard_effective = ($wildcardLeaked.Count -eq 0)
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '06-recursive-and-exclusions'
    host = Get-HostFacts
    measurements = @(
        [pscustomobject]@{ scan='recursive'; wall_s=$s1.wall_seconds; cpu_s=$s1.cpu_seconds; cpu_pct=$s1.cpu_percent_of_all; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; read_mbps=$s1.read_mbps; exit=$s1.exit_code },
        [pscustomobject]@{ scan='nonrecursive'; wall_s=$s2.wall_seconds; cpu_s=$s2.cpu_seconds; cpu_pct=$s2.cpu_percent_of_all; peak_ram_mb=$s2.peak_working_set_mb; read_mb=$s2.read_mb; read_mbps=$s2.read_mbps; exit=$s2.exit_code },
        [pscustomobject]@{ scan='excluded_dir'; wall_s=$s3.wall_seconds; cpu_s=$s3.cpu_seconds; cpu_pct=$s3.cpu_percent_of_all; peak_ram_mb=$s3.peak_working_set_mb; read_mb=$s3.read_mb; read_mbps=$s3.read_mbps; exit=$s3.exit_code },
        [pscustomobject]@{ scan='excluded_ext'; wall_s=$s4.wall_seconds; cpu_s=$s4.cpu_seconds; cpu_pct=$s4.cpu_percent_of_all; peak_ram_mb=$s4.peak_working_set_mb; read_mb=$s4.read_mb; read_mbps=$s4.read_mbps; exit=$s4.exit_code },
        [pscustomobject]@{ scan='wildcard'; wall_s=$s5.wall_seconds; cpu_s=$s5.cpu_seconds; cpu_pct=$s5.cpu_percent_of_all; peak_ram_mb=$s5.peak_working_set_mb; read_mb=$s5.read_mb; read_mbps=$s5.read_mbps; exit=$s5.exit_code },
        [pscustomobject]@{ scan='overlapping'; wall_s=$s6.wall_seconds; cpu_s=$s6.cpu_seconds; cpu_pct=$s6.cpu_percent_of_all; peak_ram_mb=$s6.peak_working_set_mb; read_mb=$s6.read_mb; read_mbps=$s6.read_mbps; exit=$s6.exit_code }
    )
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

"recursive groups=$($g1.Count) nonrec groups=$(@(Get-CzkawkaGroups -JsonPath $json2).Count) excl leaked=$($excludedLeaked.Count) wild leaked=$($wildcardLeaked.Count) overlap groups=$(@(Get-CzkawkaGroups -JsonPath $json6).Count)"