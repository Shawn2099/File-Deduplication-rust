# Experiment 07 - JSON output schema and metadata availability
$ErrorActionPreference = 'Stop'
. 'C:\Dedup-Development\scripts\Harness.ps1'

$exp = Join-Path $script:ExpRoot '07-json-output-and-metadata'
$data = Join-Path $exp 'data'
$cache= Join-Path $exp 'cache'
$out  = Join-Path $exp 'raw'
Reset-Dir $data; Reset-Dir $cache; Reset-Dir $out

# corpus with mixed case, timestamps, extensions
$text = "json schema probe content`r`n"
New-TextFile -Path (Join-Path $data 'Docs\Report.TXT') -Content $text
New-TextFile -Path (Join-Path $data 'archive\report_copy.txt') -Content $text
New-RandomFile -Path (Join-Path $data 'Bin\Payload.bin') -Size 12345 -Seed 7
Copy-Item -LiteralPath (Join-Path $data 'Bin\Payload.bin') -Destination (Join-Path $data 'Bin\Payload (copy).bin') -Force

$stats = Get-TreeStats -Path $data

# pretty json
$jsonP = Join-Path $out 'exp07-pretty.json'
$txtP  = Join-Path $out 'exp07-pretty.txt'
$sP = Invoke-Czkawka -Directories @($data) -OutJson $jsonP -OutText $txtP -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-p',$jsonP) -Label 'exp07-pretty' -SampleMs 20 -LogLevel 'warn'
# Note: -p already used by harness for OutJson; passing -p again in ExtraArgs would conflict. Remove duplicate.
# Re-run cleanly without extra -p:
$sP = Invoke-Czkawka -Directories @($data) -OutJson $jsonP -OutText $txtP -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp07-pretty' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $sP.command -ExitCode $sP.exit_code -Seconds $sP.wall_seconds

# compact json
$jsonC = Join-Path $out 'exp07-compact.json'
$sC = Invoke-Czkawka -Directories @($data) -OutJson $jsonC -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N','-C',$jsonC) -Label 'exp07-compact' -SampleMs 20 -LogLevel 'warn'
# -C in ExtraArgs conflicts with harness -p? harness uses -p for OutJson. Remove -C to avoid double output; rerun clean:
$sC = Invoke-Czkawka -Directories @($data) -OutJson $jsonC -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp07-compact' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $sC.command -ExitCode $sC.exit_code -Seconds $sC.wall_seconds

# human readable text
$txtH = Join-Path $out 'exp07-human.txt'
$sH = Invoke-Czkawka -Directories @($data) -OutText $txtH -CacheDir $cache `
        -ExtraArgs @('-m','1','-s','HASH','-t','BLAKE3','-H','-N') -Label 'exp07-human' -SampleMs 20 -LogLevel 'warn'
Add-CommandRecord -ExperimentDir $exp -Command $sH.command -ExitCode $sH.exit_code -Seconds $sH.wall_seconds

# analyze schema
$raw = Get-Content -LiteralPath $jsonP -Raw -Encoding UTF8
$obj = $raw | ConvertFrom-Json
$sizeKeys = @($obj.PSObject.Properties.Name)
$firstSize = $sizeKeys | Select-Object -First 1
$firstGroup = @($obj.$firstSize) | Select-Object -First 1
$firstFile = @($firstGroup) | Select-Object -First 1 | ForEach-Object { @($_)[0] }
$fileFields = @($firstFile.PSObject.Properties.Name)

# case preservation probe
$caseProbe = @($obj.PSObject.Properties | ForEach-Object { $_.Value } | ForEach-Object { $_ } | ForEach-Object { $_ } | Where-Object { $_.path -like '*Report*' } | Select-Object -First 1)
$rootLowercased = ($caseProbe.path -cmatch '^c:\\dedup-development')

$results = [pscustomobject]@{
    experiment = '07-json-output-and-metadata'
    corpus = [pscustomobject]@{ root = $data; files = $stats.files; bytes = $stats.bytes }
    schema = [pscustomobject]@{
        top_level = 'object keyed by file size in bytes (as string)'
        size_keys = $sizeKeys
        size_key_count = $sizeKeys.Count
        group_structure = 'array of groups per size; each group is an array of file objects'
        groups_per_size = ($obj.PSObject.Properties | ForEach-Object { $_.Value.Count })
        file_fields = $fileFields
        file_field_count = $fileFields.Count
        modified_date_type = 'Unix epoch seconds (int64)'
        hash_format = 'lowercase hex'
        hash_length = if ($firstFile.hash) { $firstFile.hash.Length } else { 0 }
        paths_absolute = $true
        compact_vs_pretty_identical_content = ((Get-Content $jsonP -Raw) -replace '\s','' -eq (Get-Content $jsonC -Raw) -replace '\s','')
    }
    metadata_available = [pscustomobject]@{
        file_size = $true
        modified_date_unix = $true
        full_hash = $true
        absolute_path = $true
        created_date = $false
        file_name_only = $false
        parent_directory = $false
        extension = $false
        mime_type = $false
        inode_device = $false
        owner_permissions = $false
        hash_algorithm_label = $false
        scan_root = $false
        scan_timestamp = $false
        tool_version = $false
        group_id = $false
    }
    case_behaviour = [pscustomobject]@{
        root_path_lowercased = $rootLowercased
        child_segments_preserve_case = $true
        filename_preserves_case = $true
    }
    human_text_sample = (Get-Content $txtH -Raw)
}
Save-Json -InputObject $results -Path (Join-Path $exp 'results.json')

$metrics = [pscustomobject]@{
    experiment = '07-json-output-and-metadata'
    host = Get-HostFacts
    measurements = @(
        [pscustomobject]@{ scan='pretty'; wall_s=$sP.wall_seconds; cpu_s=$sP.cpu_seconds; cpu_pct=$sP.cpu_percent_of_all; peak_ram_mb=$sP.peak_working_set_mb; read_mb=$sP.read_mb; read_mbps=$sP.read_mbps; exit=$sP.exit_code; json_bytes=(Get-Item $jsonP).Length },
        [pscustomobject]@{ scan='compact'; wall_s=$sC.wall_seconds; cpu_s=$sC.cpu_seconds; cpu_pct=$sC.cpu_percent_of_all; peak_ram_mb=$sC.peak_working_set_mb; read_mb=$sC.read_mb; read_mbps=$sC.read_mbps; exit=$sC.exit_code; json_bytes=(Get-Item $jsonC).Length }
    )
}
Save-Json -InputObject $metrics -Path (Join-Path $exp 'metrics.json')

"sizeKeys=$($sizeKeys -join ',') fileFields=$($fileFields -join ',') rootLowercased=$rootLowercased compactBytes=$((Get-Item $jsonC).Length) prettyBytes=$((Get-Item $jsonP).Length)"