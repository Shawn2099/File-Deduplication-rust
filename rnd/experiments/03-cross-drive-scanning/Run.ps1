# Experiment 03 - Cross-drive scanning: combined scan across multiple drive letters
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp = Join-Path $script:ExpRoot '03-cross-drive-scanning'
$base = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $base; Reset-Dir $cache; Reset-Dir $out

# Three "drives" via subst (same physical volume - disclosed in findings)
$driveE = Join-Path $base 'driveE'
$driveF = Join-Path $base 'driveF'
$driveC = Join-Path $base 'driveC'
foreach ($d in $driveE,$driveF,$driveC) { New-Item -ItemType Directory -Force -Path $d | Out-Null }

# subst drive letters
foreach ($pair in @(@('E:',$driveE),@('F:',$driveF))) {
    $letter = $pair[0]; $path = $pair[1]
    & subst $letter $path 2>&1 | Out-Null
    if (-not (Test-Path "$letter\")) { throw "subst $letter failed" }
}
# Ensure drive C side uses a distinct folder (not C:\ itself) to avoid scanning the whole disk
$marker = Join-Path $driveC 'cside.txt'
New-TextFile -Path $marker -Content 'c-side unique'

# corpus: one duplicate group spanning all three drives
$shared = 'CROSS DRIVE SHARED CONTENT 0123456789 ' * 200
New-TextFile -Path (Join-Path $driveE 'shared.txt') -Content $shared
New-TextFile -Path (Join-Path $driveF 'nested\deep\shared-copy.txt') -Content $shared
New-TextFile -Path (Join-Path $driveC 'shared-renamed.dat') -Content $shared
# negative controls
New-TextFile -Path (Join-Path $driveE 'only-e.txt') -Content 'only on E'
New-TextFile -Path (Join-Path $driveF 'only-f.txt') -Content 'only on F'

$stats = Get-TreeStats -Path $base

# combined scan
$json1 = Join-Path $out 'exp03-combined.json'
$txt1  = Join-Path $out 'exp03-combined.txt'
$s1 = Invoke-Czkawka -Directories @('E:\','F:\',$driveC) -OutJson $json1 -OutText $txt1 -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp03-combined' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s1.command -ExitCode $s1.exit_code -Seconds $s1.wall_seconds

$groups = @(Get-CzkawkaGroups -JsonPath $json1)
# verify the cross-drive group has members on E:, F:, and driveC
$crossGroup = @($groups | Where-Object {
    $paths = @($_.files | ForEach-Object { $_.path })
    ($paths -match 'drivee') -and ($paths -match 'drivef') -and ($paths -match 'drivec')
})
$groupedPaths = @($groups | ForEach-Object { $_.files } | ForEach-Object { $_.path })

# non-existent drive test
$json2 = Join-Path $out 'exp03-missing-drive.json'
$s2 = Invoke-Czkawka -Directories @('Z:\nonexistent') -OutJson $json2 -CacheDir '' `
        -ExtraArgs @('-m','1','-H','-N') -Label 'exp03-missing-drive' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s2.command -ExitCode $s2.exit_code -Seconds $s2.wall_seconds -Note 'non-existent drive letter'

# overlapping paths test: scan E:\ and E:\nested together
New-Item -ItemType Directory -Force -Path 'E:\nested' | Out-Null
New-TextFile -Path 'E:\nested\dup.txt' -Content $shared
$json3 = Join-Path $out 'exp03-overlap.json'
$s3 = Invoke-Czkawka -Directories @('E:\','E:\nested') -OutJson $json3 -CacheDir '' `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp03-overlap' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $s3.command -ExitCode $s3.exit_code -Seconds $s3.wall_seconds -Note 'overlapping scan roots'

$results = [pscustomobject]@{
    experiment = '03-cross-drive-scanning'
    corpus = [pscustomobject]@{ root = $base; files = $stats.files; bytes = $stats.bytes }
    scans = [pscustomobject]@{
        combined = [pscustomobject]@{ exit_code=$s1.exit_code; wall_seconds=$s1.wall_seconds; cpu_seconds=$s1.cpu_seconds; peak_ram_mb=$s1.peak_working_set_mb; groups_found=$groups.Count }
        missing_drive = [pscustomobject]@{ exit_code=$s2.exit_code; wall_seconds=$s2.wall_seconds; stderr=$s2.stderr }
        overlapping = [pscustomobject]@{ exit_code=$s3.exit_code; wall_seconds=$s3.wall_seconds; groups_found=(@(Get-CzkawkaGroups -JsonPath $json3).Count) }
    }
    cross_drive_group_found = ($crossGroup.Count -gt 0)
    cross_drive_group_member_count = if ($crossGroup.Count -gt 0) { $crossGroup[0].file_count } else { 0 }
    drive_letters_present_in_paths = @($groupedPaths | ForEach-Object { ($_ -split '\\')[0] } | Sort-Object -Unique)
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '03-cross-drive-scanning'
    host = Get-HostFacts
    measurements = @(
        [pscustomobject]@{ scan='combined'; wall_s=$s1.wall_seconds; cpu_s=$s1.cpu_seconds; cpu_pct=$s1.cpu_percent_of_all; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; read_mbps=$s1.read_mbps; exit=$s1.exit_code },
        [pscustomobject]@{ scan='missing_drive'; wall_s=$s2.wall_seconds; cpu_s=$s2.cpu_seconds; cpu_pct=$s2.cpu_percent_of_all; peak_ram_mb=$s2.peak_working_set_mb; read_mb=$s2.read_mb; read_mbps=$s2.read_mbps; exit=$s2.exit_code },
        [pscustomobject]@{ scan='overlapping'; wall_s=$s3.wall_seconds; cpu_s=$s3.cpu_seconds; cpu_pct=$s3.cpu_percent_of_all; peak_ram_mb=$s3.peak_working_set_mb; read_mb=$s3.read_mb; read_mbps=$s3.read_mbps; exit=$s3.exit_code }
    )
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

# cleanup subst
foreach ($letter in 'E:','F:') { & subst $letter /D 2>&1 | Out-Null }

"crossGroup=$($crossGroup.Count) groups=$($groups.Count) missingExit=$($s2.exit_code) overlapExit=$($s3.exit_code)"
$groupedPaths | Sort-Object