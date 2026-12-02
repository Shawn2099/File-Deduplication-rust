param(
    [string]$Binary = 'C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference = 'Stop'
if (-not $RunAfterSuiteBuild) { throw 'Suite-build gate: build all remaining harnesses and get user authorization before running this experiment.' }
$root = $PSScriptRoot
$fixture = Join-Path $root 'data'
$tag = Get-Date -Format 'yyyyMMdd-HHmmss'
$runs = Join-Path $root (Join-Path 'runs' $tag)
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) { throw "Executable missing: $Binary" }
if (Test-Path -LiteralPath $fixture) { throw "Fixture exists; refusing overwrite: $fixture" }
if (Test-Path -LiteralPath $runs) { throw "Run output exists; refusing overwrite: $runs" }
New-Item -ItemType Directory -Path $fixture,$runs -Force | Out-Null

function New-Payload([int]$Length,[int]$Seed) {
    $b=New-Object byte[] $Length
    $r=New-Object System.Random($Seed)
    $r.NextBytes($b)
    return ,$b
}
function Save-Pair([int]$Length,[string]$Label,[int]$Seed) {
    $a=New-Payload $Length $Seed
    foreach($name in @("$Label-a.bin","$Label-b.bin")) {
        [IO.File]::WriteAllBytes((Join-Path $fixture $name),$a)
    }
}
function Get-Truth {
    $m=@(Get-ChildItem -LiteralPath $fixture -File | ForEach-Object {
        [pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}
    })
    $m | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
    $keys=@()
    foreach($g in @($m|Where-Object {$_.size -gt 0}|Group-Object sha256|Where-Object {$_.Count -gt 1})) {
        $keys += (@($g.Group.path|Sort-Object) -join '|')
    }
    return ,$keys
}
function Run-Scan([string]$Name,[string]$Cache,[switch]$Disable,[switch]$Prehash,[switch]$CustomThresholds) {
    $dir=Join-Path $runs $Name
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    $json=Join-Path $dir 'results.json'
    $engineArgs=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-C',$json,'-N','-W')
    if($Disable){$engineArgs += '-H'}
    if($Prehash){$engineArgs += '-u'}
    if($CustomThresholds){$engineArgs += @('-c','257144','-Z','257144')}
    $old=$env:CZKAWKA_CACHE_PATH
    $env:CZKAWKA_CACHE_PATH=$Cache
    $watch=[Diagnostics.Stopwatch]::StartNew()
    try {
        & $Binary @engineArgs 1> (Join-Path $dir 'stdout.txt') 2> (Join-Path $dir 'stderr.txt')
        $code=$LASTEXITCODE
    } finally {$watch.Stop();$env:CZKAWKA_CACHE_PATH=$old}
    if($code -ne 0){throw "$Name exited $code; inspect its captured stderr."}
    if(-not(Test-Path -LiteralPath $json -PathType Leaf)){throw "$Name did not create a fresh JSON result."}
    $parsed=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Encoding UTF8 -Raw)
    $actual=@()
    foreach($prop in $parsed.PSObject.Properties){foreach($g in $prop.Value){
        $paths=@($g|ForEach-Object {[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2){throw "$Name emitted a group with fewer than two files."}
        if(@($paths|Select-Object -Unique).Count -ne $paths.Count){throw "$Name emitted a repeated path in one group."}
        $hashes=@($g|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$Name emitted a missing or inconsistent BLAKE3 value."}
        foreach($f in $g){if(-not(Test-Path -LiteralPath $f.path -PathType Leaf)){throw "$Name emitted a missing path."};if([int64](Get-Item $f.path).Length -ne [int64]$f.size){throw "$Name emitted a size mismatch."};if([int64]$f.size -ne [int64]$prop.Name){throw "$Name group key and member size disagree."}}
        $actual += ($paths -join '|')
    }}
    $truth=Get-Truth
    if(@($actual|Select-Object -Unique).Count -ne $actual.Count){throw "$Name emitted a repeated duplicate group."}
    $missing=@($truth|Where-Object {$_ -notin $actual})
    $extra=@($actual|Where-Object {$_ -notin $truth})
    if($missing.Count -or $extra.Count){throw "$Name SHA-256 membership mismatch: missing=$($missing.Count), extra=$($extra.Count)"}
    $cacheFiles=@()
    if(Test-Path $Cache){$cacheFiles=@(Get-ChildItem -LiteralPath $Cache -Recurse -File -ErrorAction SilentlyContinue|ForEach-Object {[pscustomobject]@{name=$_.Name;size_bytes=$_.Length;last_write_time=$_.LastWriteTime.ToString('o')}})}
    [pscustomobject]@{name=$Name;arguments=$engineArgs;exit_code=$code;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);groups=$actual.Count;membership_match=$true;json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();cache_files=$cacheFiles;json=$json}
}

$help=& $Binary dup --help 2>&1 | Out-String
foreach($option in @('--minimal-cached-file-size','--minimal-prehash-cache-file-size','--use-prehash-cache','--disable-cache','--compact-file-to-save')) {
    if($help -notmatch [regex]::Escape($option)){throw "Installed help lacks $option; do not assume it is supported."}
}
if($help -notmatch '257144'){throw 'Installed help no longer documents the 257144-byte threshold; update the test values from verified help before running.'}

Save-Pair 257143 'below' 15001
Save-Pair 257144 'at' 15002
Save-Pair 257145 'above' 15003
$initialTruth=Get-Truth
if($initialTruth.Count -ne 3){throw "Boundary fixture should contain exactly three duplicate groups; ground truth found $($initialTruth.Count)."}
$defaultCache=Join-Path $runs 'cache-default'
$thresholdCache=Join-Path $runs 'cache-thresholds'
$prehashCache=Join-Path $runs 'cache-prehash-thresholds'
$noCache=Join-Path $runs 'cache-disabled'
New-Item -ItemType Directory -Path $defaultCache,$thresholdCache,$prehashCache,$noCache -Force | Out-Null

$records=[System.Collections.Generic.List[object]]::new()
$records.Add((Run-Scan 'fresh-disabled' $noCache -Disable))
$records.Add((Run-Scan 'default-cache-cold' $defaultCache))
$records.Add((Run-Scan 'thresholds-cold' $thresholdCache -CustomThresholds))
$records.Add((Run-Scan 'prehash-thresholds-cold' $prehashCache -Prehash -CustomThresholds))
$records.Add((Run-Scan 'prehash-thresholds-warm' $prehashCache -Prehash -CustomThresholds))

$summary=[pscustomobject]@{experiment='phase2-item15-cache-options-persistence';engine=(Get-Item $Binary).FullName;fixture=$fixture;runs=$records;result='PASS';performance_claim='none; single-fixture timings are descriptive only'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Completed $($records.Count) membership-verified scans. Evidence: $runs"
