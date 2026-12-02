param(
    [string]$Binary = 'C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference = 'Stop'
if (-not $RunAfterSuiteBuild) {
    throw 'Suite-build gate: do not execute until all experiment harnesses are built and the user authorizes the run. Pass -RunAfterSuiteBuild only then.'
}

$root = $PSScriptRoot
$fixture = Join-Path $root 'data'
$runTag = Get-Date -Format 'yyyyMMdd-HHmmss'
$runsRoot = Join-Path $root (Join-Path 'runs' $runTag)
$standardCache = Join-Path $runsRoot 'cache-standard'
$prehashCache = Join-Path $runsRoot 'cache-prehash'
$disabledCache = Join-Path $runsRoot 'cache-disabled'

if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) { throw "Czkawka executable not found: $Binary" }
if (Test-Path -LiteralPath $fixture) { throw "Generated fixture already exists; refusing to overwrite: $fixture" }
if (Test-Path -LiteralPath $runsRoot) { throw "Run folder already exists; refusing to overwrite: $runsRoot" }

New-Item -ItemType Directory -Path $fixture,$runsRoot,$standardCache,$prehashCache,$disabledCache -Force | Out-Null

function New-Bytes {
    param([int]$Length, [int]$Seed)
    $bytes = New-Object byte[] $Length
    $rng = New-Object System.Random($Seed)
    $rng.NextBytes($bytes)
    return ,$bytes
}

function Write-Generated {
    param([string]$RelativePath, [byte[]]$Bytes)
    $path = Join-Path $fixture $RelativePath
    $parent = Split-Path -Parent $path
    New-Item -ItemType Directory -Path $parent -Force | Out-Null
    [IO.File]::WriteAllBytes($path, $Bytes)
}

function Get-Manifest {
    param([Parameter(Mandatory)][string]$Name)
    $files = @(Get-ChildItem -LiteralPath $fixture -Recurse -Force -File)
    $rows = @($files | ForEach-Object {
        [pscustomobject]@{
            path = [IO.Path]::GetFullPath($_.FullName)
            size = [int64]$_.Length
            sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        }
    })
    $manifestPath = Join-Path $runsRoot ("$Name-sha256-manifest.json")
    $rows | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
    return ,$rows
}

function Get-ExpectedKeys {
    param([object[]]$Manifest)
    $keys = @()
    foreach ($group in @($Manifest | Where-Object { $_.size -gt 0 } | Group-Object sha256 | Where-Object { $_.Count -gt 1 })) {
        $paths = @($group.Group | ForEach-Object { $_.path.ToLowerInvariant() } | Sort-Object)
        $keys += ($paths -join '|')
    }
    return ,$keys
}

function Get-ActualKeys {
    param([string]$JsonPath)
    if (-not (Test-Path -LiteralPath $JsonPath -PathType Leaf)) { throw "Expected fresh JSON output is missing: $JsonPath" }
    $json = ConvertFrom-Json -InputObject (Get-Content -LiteralPath $JsonPath -Encoding UTF8 -Raw)
    $keys = @()
    foreach ($sizeProperty in $json.PSObject.Properties) {
        foreach ($group in $sizeProperty.Value) {
            $paths = @($group | ForEach-Object { [IO.Path]::GetFullPath($_.path).ToLowerInvariant() } | Sort-Object)
            if ($paths.Count -lt 2) { throw "Engine emitted a group with fewer than two paths: $JsonPath" }
            if (@($paths | Select-Object -Unique).Count -ne $paths.Count) { throw "Engine emitted a duplicate path within one group: $JsonPath" }
            $engineHashes = @($group | ForEach-Object { ([string]$_.hash).ToLowerInvariant() } | Select-Object -Unique)
            if ($engineHashes.Count -ne 1 -or $engineHashes[0] -notmatch '^[0-9a-f]{64}$') { throw "Engine group has missing or inconsistent BLAKE3 values: $JsonPath" }
            foreach ($file in $group) {
                if (-not (Test-Path -LiteralPath $file.path -PathType Leaf)) { throw "Engine path does not exist: $($file.path)" }
                if ([int64](Get-Item -LiteralPath $file.path).Length -ne [int64]$file.size) { throw "Engine size mismatch: $($file.path)" }
                if ([int64]$file.size -ne [int64]$sizeProperty.Name) { throw "Engine group key and member size disagree: $($file.path)" }
            }
            $keys += ($paths -join '|')
        }
    }
    return ,$keys
}

function Assert-Membership {
    param([string]$Label, [string[]]$Expected, [string[]]$Actual)
    if (@($Expected | Select-Object -Unique).Count -ne $Expected.Count) { throw "$Label ground truth contains duplicate group keys" }
    if (@($Actual | Select-Object -Unique).Count -ne $Actual.Count) { throw "$Label engine output contains duplicate group keys" }
    $missing = @($Expected | Where-Object { $_ -notin $Actual })
    $extra = @($Actual | Where-Object { $_ -notin $Expected })
    if ($missing.Count -or $extra.Count) {
        throw "$Label membership mismatch: missing=$($missing.Count), extra=$($extra.Count)"
    }
}

function Invoke-Scan {
    param(
        [string]$Name,
        [string]$CachePath,
        [switch]$DisableCache,
        [switch]$UsePrehash
    )
    $outDir = Join-Path $runsRoot $Name
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    $jsonPath = Join-Path $outDir 'results.json'
    $stdoutPath = Join-Path $outDir 'stdout.txt'
    $stderrPath = Join-Path $outDir 'stderr.txt'
    $engineArgs = @('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-C',$jsonPath,'-N','-W')
    if ($DisableCache) { $engineArgs += '-H' }
    if ($UsePrehash) { $engineArgs += '-u' }
    $oldCachePath = $env:CZKAWKA_CACHE_PATH
    $env:CZKAWKA_CACHE_PATH = $CachePath
    $watch = [Diagnostics.Stopwatch]::StartNew()
    try {
        & $Binary @engineArgs 1> $stdoutPath 2> $stderrPath
        $exitCode = $LASTEXITCODE
    } finally {
        $watch.Stop()
        $env:CZKAWKA_CACHE_PATH = $oldCachePath
    }
    if ($exitCode -ne 0) { throw "$Name failed with exit code $exitCode; see $stderrPath" }
    $cacheFiles = @()
    if (Test-Path -LiteralPath $CachePath) {
        $cacheFiles = @(Get-ChildItem -LiteralPath $CachePath -Recurse -File -ErrorAction SilentlyContinue | ForEach-Object {
            [pscustomobject]@{name=$_.Name;size_bytes=$_.Length;last_write_time=$_.LastWriteTime.ToString('o')}
        })
    }
    [pscustomobject]@{
        name = $Name
        arguments = $engineArgs
        exit_code = $exitCode
        duration_seconds = [Math]::Round($watch.Elapsed.TotalSeconds,3)
        json_path = $jsonPath
        stdout_path = $stdoutPath
        stderr_path = $stderrPath
        cache_path = $CachePath
        cache_files = $cacheFiles
    }
}

# Verify options against this exact installed executable before using them.
$helpText = (& $Binary dup --help 2>&1 | Out-String)
if ($helpText -notmatch '--disable-cache' -or $helpText -notmatch '--use-prehash-cache' -or $helpText -notmatch '--compact-file-to-save') {
    throw 'Installed dup --help does not contain the documented cache/JSON options; stop and update the evidence before running.'
}

$large = New-Bytes -Length 524288 -Seed 130013
$small = New-Bytes -Length 65536 -Seed 130014
$change = New-Bytes -Length 524288 -Seed 130015
Write-Generated 'large\large-a.bin' $large
Write-Generated 'large\large-b.bin' $large
Write-Generated 'small\small-a.bin' $small
Write-Generated 'small\small-b.bin' $small
Write-Generated 'negative\same-size-a.bin' (New-Bytes -Length 524288 -Seed 130016)
Write-Generated 'negative\same-size-b.bin' (New-Bytes -Length 524288 -Seed 130017)
Write-Generated 'changed\source.bin' $change
Write-Generated 'changed\copy.bin' $change

$scanRecords = [System.Collections.Generic.List[object]]::new()
foreach ($scan in @(
    (Invoke-Scan 'fresh-no-cache' $disabledCache -DisableCache),
    (Invoke-Scan 'standard-cache-cold' $standardCache),
    (Invoke-Scan 'prehash-cold' $prehashCache -UsePrehash),
    (Invoke-Scan 'prehash-warm' $prehashCache -UsePrehash)
)) {
    $manifest = Get-Manifest $scan.name
    $expected = Get-ExpectedKeys $manifest
    $actual = Get-ActualKeys $scan.json_path
    Assert-Membership $scan.name $expected $actual
    $scanRecords.Add([pscustomobject]@{scan=$scan;expected_group_count=$expected.Count;actual_group_count=$actual.Count;membership_match=$true})
}

# Same-size content change must invalidate stale cache membership.
$changedPath = Join-Path $fixture 'changed\copy.bin'
$preservedWriteTimeUtc = [IO.File]::GetLastWriteTimeUtc($changedPath)
$changedBytes = [IO.File]::ReadAllBytes($changedPath)
$changedBytes[0] = [byte]($changedBytes[0] -bxor 255)
[IO.File]::WriteAllBytes($changedPath,$changedBytes)
[IO.File]::SetLastWriteTimeUtc($changedPath,$preservedWriteTimeUtc)
if ([IO.File]::GetLastWriteTimeUtc($changedPath) -ne $preservedWriteTimeUtc) { throw 'Could not preserve the changed fixture file timestamp; same-time stale-cache case is invalid.' }
$manifest = Get-Manifest 'same-size-modified'
$expected = Get-ExpectedKeys $manifest
foreach ($scan in @(
    (Invoke-Scan 'prehash-after-same-size-change' $prehashCache -UsePrehash),
    (Invoke-Scan 'fresh-after-same-size-change' $disabledCache -DisableCache)
)) {
    $actual = Get-ActualKeys $scan.json_path
    Assert-Membership $scan.name $expected $actual
    $scanRecords.Add([pscustomobject]@{scan=$scan;expected_group_count=$expected.Count;actual_group_count=$actual.Count;membership_match=$true})
}

# A new duplicate added after cache priming must join its content group.
$newCopy = Join-Path $fixture 'large\large-c.bin'
[IO.File]::Copy((Join-Path $fixture 'large\large-a.bin'),$newCopy)
$manifest = Get-Manifest 'new-copy-added'
$expected = Get-ExpectedKeys $manifest
$scan = Invoke-Scan 'prehash-after-new-copy' $prehashCache -UsePrehash
$actual = Get-ActualKeys $scan.json_path
Assert-Membership $scan.name $expected $actual
$scanRecords.Add([pscustomobject]@{scan=$scan;expected_group_count=$expected.Count;actual_group_count=$actual.Count;membership_match=$true})

$summary = [pscustomobject]@{
    experiment = 'phase2-item13-hashing-modes-prehash'
    engine = (Get-Item $Binary).FullName
    fixture_root = $fixture
    runs = $scanRecords
    result = 'PASS'
    note = 'Single fixture run; timing values are not comparative performance evidence.'
}
$summary | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $runsRoot 'summary.json') -Encoding UTF8
Write-Output "Completed with matching SHA-256 membership for $($scanRecords.Count) scans. Evidence: $runsRoot"
