# Experiment 4 - large-file performance (scaled to the available disk budget)
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Common.ps1'

$base = 'C:\Dedup-Development\experiments\04-large-file-performance'
$data = Join-Path $base 'data'
$results = 'C:\Dedup-Development\results'

if (Test-Path -LiteralPath (Join-Path $results 'exp04-summary.json')) { throw 'Refusing to overwrite existing experiment 04 results.' }
if (Test-Path -LiteralPath (Join-Path $base 'data')) { throw "Refusing to overwrite existing corpus: $(Join-Path $base 'data')" }

$uniqueCount = 100
$uniqueSize = 1MB
$dupCount = 10
$sameSizeCount = 10
$largeCount = 3
$largeSize = 20MB

if (-not (Test-Path -LiteralPath (Join-Path $data 'unique\f0000.bin'))) {
    if (Test-Path -LiteralPath $data) { throw "Refusing to overwrite a non-empty experiment corpus: $data" }
    New-Item -ItemType Directory -Force -Path (Join-Path $data 'unique') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $data 'duplicates') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $data 'same-size-different') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $data 'large') | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $data 'large-duplicates') | Out-Null

    for ($i = 0; $i -lt $uniqueCount; $i++) {
        New-RandomFile -Path (Join-Path $data ('unique\f{0:D4}.bin' -f $i)) -Size $uniqueSize -Seed (10000 + $i)
    }
    for ($i = 0; $i -lt $dupCount; $i++) {
        Copy-TestFile -Source (Join-Path $data ('unique\f{0:D4}.bin' -f $i)) -Destination (Join-Path $data ('duplicates\dup_f{0:D4}.bin' -f $i))
    }
    for ($i = 0; $i -lt $sameSizeCount; $i++) {
        New-RandomFile -Path (Join-Path $data ('same-size-different\ss{0:D2}.bin' -f $i)) -Size $uniqueSize -Seed (20000 + $i)
    }
    for ($i = 0; $i -lt $largeCount; $i++) {
        New-RandomFile -Path (Join-Path $data ('large\large{0:D2}.bin' -f $i)) -Size $largeSize -Seed (30000 + $i)
        Copy-TestFile -Source (Join-Path $data ('large\large{0:D2}.bin' -f $i)) -Destination (Join-Path $data ('large-duplicates\large{0:D2}_copy.bin' -f $i))
    }
}

$files = @(Get-ChildItem -LiteralPath $data -Recurse -File)
$totalBytes = ($files | Measure-Object -Property Length -Sum).Sum
$freeBefore = (Get-PSDrive C).Free

$runs = @(
    @{ name = 'hash_all_threads_run1'; args = @('-m','1','-s','HASH','-t','BLAKE3','-T','0','-H') },
    @{ name = 'hash_all_threads_run2'; args = @('-m','1','-s','HASH','-t','BLAKE3','-T','0','-H') },
    @{ name = 'hash_1_thread';        args = @('-m','1','-s','HASH','-t','BLAKE3','-T','1','-H') },
    @{ name = 'hash_4_threads';       args = @('-m','1','-s','HASH','-t','BLAKE3','-T','4','-H') },
    @{ name = 'size_only_no_hash';    args = @('-m','1','-s','SIZE','-T','0','-H') }
)

$scanResults = @()
foreach ($run in $runs) {
    $scan = Invoke-CzkawkaScan `
        -Directories $data `
        -OutJson (Join-Path $results ("exp04-{0}.json" -f $run.name)) `
        -CacheDir (Join-Path $base ("cache\" + $run.name)) `
        -ExtraArgs $run.args `
        -Label ("exp04-" + $run.name) `
        -SampleMs 50
    $groups = @(Get-CzkawkaGroups -JsonPath $scan.json_path)
    $scan | Add-Member -NotePropertyName group_count -NotePropertyValue $groups.Count
    $scan | Add-Member -NotePropertyName hash_seconds -NotePropertyValue (if ($scan.stage_ms.ContainsKey('full_hashing')) { [Math]::Round($scan.stage_ms['full_hashing'] / 1000.0, 3) } else { 0 })
    $scan | Add-Member -NotePropertyName prehash_seconds -NotePropertyValue (if ($scan.stage_ms.ContainsKey('prehashing')) { [Math]::Round($scan.stage_ms['prehashing'] / 1000.0, 3) } else { 0 })
    $scan | Add-Member -NotePropertyName scan_stage_seconds -NotePropertyValue (if ($scan.stage_ms.ContainsKey('find_duplicates')) { [Math]::Round($scan.stage_ms['find_duplicates'] / 1000.0, 3) } else { 0 })
    $scanResults += $scan
    Save-ObjectJson -InputObject $scan -Path (Join-Path $results ("exp04-{0}.measurement.json" -f $run.name))
    Save-ObjectJson -InputObject $groups -Path (Join-Path $results ("exp04-{0}.groups.json" -f $run.name))
}

$freeAfter = (Get-PSDrive C).Free
$summary = [pscustomobject]@{
    experiment        = '04-large-file-performance'
    data_root         = $data
    file_count        = $files.Count
    total_bytes       = [int64]$totalBytes
    total_mib         = [Math]::Round($totalBytes / 1MB, 1)
    unique_files      = $uniqueCount
    duplicate_copies  = $dupCount
    same_size_files   = $sameSizeCount
    large_files       = $largeCount
    large_file_mib    = [Math]::Round($largeSize / 1MB, 1)
    free_before_mib   = [Math]::Round($freeBefore / 1MB, 1)
    free_after_mib    = [Math]::Round($freeAfter / 1MB, 1)
    runs              = $scanResults
}
Save-ObjectJson -InputObject $summary -Path (Join-Path $results 'exp04-summary.json')

$table = $scanResults | Select-Object label,exit_code,wall_seconds,scan_stage_seconds,prehash_seconds,hash_seconds,cpu_percent_of_all,peak_working_set_mb,process_read_mb,process_read_mbps,group_count
$table | Format-Table -AutoSize
