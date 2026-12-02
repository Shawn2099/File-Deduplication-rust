# Experiment 05 - Cache behaviour
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp = Join-Path $script:ExpRoot '05-cache-performance'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

# 20 duplicate pairs, ~300 KB each (above the 257144 byte cache threshold)
$nPairs = 20
for ($i = 0; $i -lt $nPairs; $i++) {
    $bytes = 300000 + ($i * 1000)
    $seed = Join-Path $data "seed_$i.bin"
    New-RandomFile -Path $seed -Size $bytes -Seed (2000 + $i)
    Copy-Item -LiteralPath $seed -Destination (Join-Path $data "pair_${i}_a.bin") -Force
    Copy-Item -LiteralPath $seed -Destination (Join-Path $data "pair_${i}_b.bin") -Force
    Remove-Item -LiteralPath $seed -Force
}
$stats = Get-TreeStats -Path $data

$commonExtra = @('-m','1','-s','HASH','-t','BLAKE3','-u','-N')

# 1. cold scan
$json1 = Join-Path $out 'exp05-cold.json'
$txt1  = Join-Path $out 'exp05-cold.txt'
$s1 = Invoke-Czkawka -Directories @($data) -OutJson $json1 -OutText $txt1 -CacheDir $cache `
        -ExtraArgs $commonExtra -Label 'exp05-cold' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s1.command -ExitCode $s1.exit_code -Seconds $s1.wall_seconds
$cacheAfterCold = $s1.cache_after

# 2. warm scan (same process, same cache) - repeat immediately
$json2 = Join-Path $out 'exp05-warm1.json'
$txt2  = Join-Path $out 'exp05-warm1.txt'
$s2 = Invoke-Czkawka -Directories @($data) -OutJson $json2 -OutText $txt2 -CacheDir $cache `
        -ExtraArgs $commonExtra -Label 'exp05-warm1' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s2.command -ExitCode $s2.exit_code -Seconds $s2.wall_seconds

# 3. restart: new process (simulated by a fresh Invoke-Czkawka call) - same cache
$json3 = Join-Path $out 'exp05-restart.json'
$txt3  = Join-Path $out 'exp05-restart.txt'
$s3 = Invoke-Czkawka -Directories @($data) -OutJson $json3 -OutText $txt3 -CacheDir $cache `
        -ExtraArgs $commonExtra -Label 'exp05-restart' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s3.command -ExitCode $s3.exit_code -Seconds $s3.wall_seconds

# 4. disable cache comparison
$json4 = Join-Path $out 'exp05-nocache.json'
$txt4  = Join-Path $out 'exp05-nocache.txt'
$s4 = Invoke-Czkawka -Directories @($data) -OutJson $json4 -OutText $txt4 -CacheDir $cache `
        -ExtraArgs ($commonExtra + @('-H')) -Label 'exp05-nocache' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s4.command -ExitCode $s4.exit_code -Seconds $s4.wall_seconds

# 5. modify one file (append a byte) -> should break its pair
$modFile = Join-Path $data 'pair_0_a.bin'
Add-Content -LiteralPath $modFile -Value 'X' -NoNewline -Encoding ASCII
# ensure size still above threshold (it is)
$json5 = Join-Path $out 'exp05-modified.json'
$txt5  = Join-Path $out 'exp05-modified.txt'
$s5 = Invoke-Czkawka -Directories @($data) -OutJson $json5 -OutText $txt5 -CacheDir $cache `
        -ExtraArgs $commonExtra -Label 'exp05-modified' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s5.command -ExitCode $s5.exit_code -Seconds $s5.wall_seconds
$groups5 = @(Get-CzkawkaGroups -JsonPath $json5)
# the modified file should not be in any group with pair_0_b.bin
$modGrouped = @($groups5 | Where-Object { @($_.files | ForEach-Object { $_.path }) -match 'pair_0_a\.bin' })
$modStillPaired = $false
if ($modGrouped.Count -gt 0) {
    $modStillPaired = (@($modGrouped[0].files | ForEach-Object { $_.path }) -match 'pair_0_b\.bin').Count -gt 0
}

# 6. add a new duplicate file
$newDup = Join-Path $data 'pair_99_new.bin'
Copy-Item -LiteralPath (Join-Path $data 'pair_1_a.bin') -Destination $newDup -Force
$json6 = Join-Path $out 'exp05-added.json'
$txt6  = Join-Path $out 'exp05-added.txt'
$s6 = Invoke-Czkawka -Directories @($data) -OutJson $json6 -OutText $txt6 -CacheDir $cache `
        -ExtraArgs $commonExtra -Label 'exp05-added' -SampleMs 50 -LogLevel 'debug'
Add-CommandRecord -ExperimentDir $exp -Command $s6.command -ExitCode $s6.exit_code -Seconds $s6.wall_seconds
$groups6 = @(Get-CzkawkaGroups -JsonPath $json6)
$newDupGrouped = @($groups6 | Where-Object { @($_.files | ForEach-Object { $_.path }) -match 'pair_99_new\.bin' })

# cache file snapshot
$cacheFiles = @(Get-ChildItem -LiteralPath $cache -File -Force | Where-Object { $_.Name -ne 'czkawka_cli.log' } | Select-Object Name, Length, LastWriteTimeUtc)

$results = [pscustomobject]@{
    experiment = '05-cache-performance'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes }
    scans = [pscustomobject]@{
        cold = [pscustomobject]@{ exit_code=$s1.exit_code; wall_seconds=$s1.wall_seconds; cpu_seconds=$s1.cpu_seconds; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; groups_found=(@(Get-CzkawkaGroups -JsonPath $json1).Count) }
        warm1 = [pscustomobject]@{ exit_code=$s2.exit_code; wall_seconds=$s2.wall_seconds; cpu_seconds=$s2.cpu_seconds; peak_ram_mb=$s2.peak_working_set_mb; read_mb=$s2.read_mb; groups_found=(@(Get-CzkawkaGroups -JsonPath $json2).Count) }
        restart = [pscustomobject]@{ exit_code=$s3.exit_code; wall_seconds=$s3.wall_seconds; cpu_seconds=$s3.cpu_seconds; peak_ram_mb=$s3.peak_working_set_mb; read_mb=$s3.read_mb; groups_found=(@(Get-CzkawkaGroups -JsonPath $json3).Count) }
        nocache = [pscustomobject]@{ exit_code=$s4.exit_code; wall_seconds=$s4.wall_seconds; cpu_seconds=$s4.cpu_seconds; peak_ram_mb=$s4.peak_working_set_mb; read_mb=$s4.read_mb; groups_found=(@(Get-CzkawkaGroups -JsonPath $json4).Count) }
        modified = [pscustomobject]@{ exit_code=$s5.exit_code; wall_seconds=$s5.wall_seconds; cpu_seconds=$s5.cpu_seconds; peak_ram_mb=$s5.peak_working_set_mb; read_mb=$s5.read_mb; groups_found=$groups5.Count; modified_file_still_paired=$modStillPaired }
        added = [pscustomobject]@{ exit_code=$s6.exit_code; wall_seconds=$s6.wall_seconds; cpu_seconds=$s6.cpu_seconds; peak_ram_mb=$s6.peak_working_set_mb; read_mb=$s6.read_mb; groups_found=$groups6.Count; new_file_grouped=($newDupGrouped.Count -gt 0) }
    }
    cache_speedup_cold_to_warm = if ($s2.wall_seconds -gt 0) { [Math]::Round($s1.wall_seconds / $s2.wall_seconds, 2) } else { 0 }
    cache_files = $cacheFiles
    cache_correct_after_modify = (-not $modStillPaired)
    cache_correct_after_add = ($newDupGrouped.Count -gt 0)
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '05-cache-performance'
    host = Get-HostFacts
    measurements = @(
        [pscustomobject]@{ scan='cold'; wall_s=$s1.wall_seconds; cpu_s=$s1.cpu_seconds; cpu_pct=$s1.cpu_percent_of_all; peak_ram_mb=$s1.peak_working_set_mb; read_mb=$s1.read_mb; read_mbps=$s1.read_mbps; exit=$s1.exit_code },
        [pscustomobject]@{ scan='warm1'; wall_s=$s2.wall_seconds; cpu_s=$s2.cpu_seconds; cpu_pct=$s2.cpu_percent_of_all; peak_ram_mb=$s2.peak_working_set_mb; read_mb=$s2.read_mb; read_mbps=$s2.read_mbps; exit=$s2.exit_code },
        [pscustomobject]@{ scan='restart'; wall_s=$s3.wall_seconds; cpu_s=$s3.cpu_seconds; cpu_pct=$s3.cpu_percent_of_all; peak_ram_mb=$s3.peak_working_set_mb; read_mb=$s3.read_mb; read_mbps=$s3.read_mbps; exit=$s3.exit_code },
        [pscustomobject]@{ scan='nocache'; wall_s=$s4.wall_seconds; cpu_s=$s4.cpu_seconds; cpu_pct=$s4.cpu_percent_of_all; peak_ram_mb=$s4.peak_working_set_mb; read_mb=$s4.read_mb; read_mbps=$s4.read_mbps; exit=$s4.exit_code },
        [pscustomobject]@{ scan='modified'; wall_s=$s5.wall_seconds; cpu_s=$s5.cpu_seconds; cpu_pct=$s5.cpu_percent_of_all; peak_ram_mb=$s5.peak_working_set_mb; read_mb=$s5.read_mb; read_mbps=$s5.read_mbps; exit=$s5.exit_code },
        [pscustomobject]@{ scan='added'; wall_s=$s6.wall_seconds; cpu_s=$s6.cpu_seconds; cpu_pct=$s6.cpu_percent_of_all; peak_ram_mb=$s6.peak_working_set_mb; read_mb=$s6.read_mb; read_mbps=$s6.read_mbps; exit=$s6.exit_code }
    )
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

"cold=$($s1.wall_seconds) warm=$($s2.wall_seconds) restart=$($s3.wall_seconds) nocache=$($s4.wall_seconds) modPaired=$modStillPaired newGrouped=$($newDupGrouped.Count -gt 0) cacheFiles=$($cacheFiles.Count)"
$cacheFiles | Format-Table -AutoSize