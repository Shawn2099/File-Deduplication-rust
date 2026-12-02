# Experiment 04 - Performance: large files
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp = Join-Path $script:ExpRoot '04-large-file-performance'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

# pairs of identical large files
$sizes = @(64,256,512,1024)  # MB
foreach ($mb in $sizes) {
    $bytes = [int64]$mb * 1024 * 1024
    $seed = Join-Path $data "seed_$mb.bin"
    New-RandomFile -Path $seed -Size $bytes -Seed (1000 + $mb)
    New-Item -ItemType Directory -Force -Path (Join-Path $data "size_$mb") | Out-Null
    Copy-Item -LiteralPath $seed -Destination (Join-Path $data "size_$mb\copy-a.bin") -Force
    Copy-Item -LiteralPath $seed -Destination (Join-Path $data "size_$mb\copy-b.bin") -Force
    Remove-Item -LiteralPath $seed -Force
}
$stats = Get-TreeStats -Path $data

# scan per size tier to get a scaling curve, plus one combined scan
$measurements = @()
foreach ($mb in $sizes) {
    $tierDir = Join-Path $data "size_$mb"
    $json = Join-Path $out "exp04-tier$mb.json"
    $txt  = Join-Path $out "exp04-tier$mb.txt"
    $s = Invoke-Czkawka -Directories @($tierDir) -OutJson $json -OutText $txt -CacheDir $cache `
            -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label "exp04-tier-${mb}MB" -SampleMs 100 -LogLevel 'warn'
    Add-CommandRecord -ExperimentDir $exp -Command $s.command -ExitCode $s.exit_code -Seconds $s.wall_seconds
    $groups = @(Get-CzkawkaGroups -JsonPath $json)
    $measurements += [pscustomobject]@{
        size_mb = $mb; files = 2; total_mb = ($mb*2)
        wall_s = $s.wall_seconds; cpu_s = $s.cpu_seconds; cpu_pct = $s.cpu_percent_of_all
        peak_ram_mb = $s.peak_working_set_mb; peak_private_mb = $s.peak_private_mb
        read_mb = $s.read_mb; read_mbps = $s.read_mbps; exit = $s.exit_code
        groups_found = $groups.Count
        throughput_mb_per_s = if ($s.wall_seconds -gt 0) { [Math]::Round(($mb*2)/$s.wall_seconds,1) } else { 0 }
    }
}

# combined scan of all tiers
$jsonC = Join-Path $out 'exp04-combined.json'
$txtC  = Join-Path $out 'exp04-combined.txt'
$sC = Invoke-Czkawka -Directories @($data) -OutJson $jsonC -OutText $txtC -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp04-combined' -SampleMs 100 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $sC.command -ExitCode $sC.exit_code -Seconds $sC.wall_seconds

$results = [pscustomobject]@{
    experiment = '04-large-file-performance'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes; mb = $stats.mb }
    measurements = $measurements
    combined = [pscustomobject]@{ wall_s=$sC.wall_seconds; cpu_s=$sC.cpu_seconds; cpu_pct=$sC.cpu_percent_of_all; peak_ram_mb=$sC.peak_working_set_mb; read_mb=$sC.read_mb; read_mbps=$sC.read_mbps; exit=$sC.exit_code; groups_found=(@(Get-CzkawkaGroups -JsonPath $jsonC).Count) }
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '04-large-file-performance'
    host = Get-HostFacts
    measurements = $measurements
    combined = [pscustomobject]@{ wall_s=$sC.wall_seconds; cpu_s=$sC.cpu_seconds; cpu_pct=$sC.cpu_percent_of_all; peak_ram_mb=$sC.peak_working_set_mb; read_mb=$sC.read_mb; read_mbps=$sC.read_mbps; exit=$sC.exit_code }
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

# Retain generated files as reproducible evidence; do not delete the corpus here.
"done; generated corpus retained at $data"
$measurements | Format-Table -AutoSize
