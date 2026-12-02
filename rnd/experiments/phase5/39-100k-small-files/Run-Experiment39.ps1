param(
    [ValidateSet('Prepare','Scan')][string]$Mode='Prepare',
    [int]$FileCount=100000,
    [int]$DuplicateGroups=500,
    [int]$FileSizeBytes=4096,
    [long]$ReserveFreeBytes=2147483648,
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [string]$RunId,
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: finish all harnesses and obtain user authorization before running.'}
if($FileCount -lt 100000){throw 'This experiment requires at least 100,000 files.'}
if($DuplicateGroups -lt 1 -or (2*$DuplicateGroups) -ge $FileCount){throw 'DuplicateGroups must produce a positive number of pairs and leave unique controls.'}
if($FileSizeBytes -lt 512){throw 'FileSizeBytes must be at least 512.'}
if($Mode -eq 'Scan' -and -not $RunId){throw 'Supply the RunId printed by Prepare when using Scan.'}
if($RunId -and $RunId -notmatch '^[A-Za-z0-9-]{8,64}$'){throw 'RunId may contain only letters, digits, and hyphens.'}
$root=$PSScriptRoot
$dataRoot=Join-Path $root 'data'
if(-not(Test-Path -LiteralPath $dataRoot)){New-Item -ItemType Directory -Path $dataRoot|Out-Null}

function Write-Json($Value,[string]$Path){$Value|ConvertTo-Json -Depth 10|Set-Content -LiteralPath $Path -Encoding UTF8}
function Get-Expected([object[]]$Manifest){
    $expected=@()
    foreach($group in @($Manifest|Group-Object sha256|Where-Object{$_.Count -gt 1})){
        $paths=@($group.Group|ForEach-Object{$_.path}|Sort-Object)
        if($paths.Count -ne 2){throw "Ground truth has an unexpected duplicate cardinality $($paths.Count)."}
        $expected+=($paths -join '|')
    }
    return @($expected|Sort-Object)
}
function Read-Groups([string]$JsonPath){
    if(-not(Test-Path -LiteralPath $JsonPath)){throw 'Czkawka did not create result JSON.'}
    $obj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $JsonPath -Raw -Encoding UTF8)
    $groups=@()
    foreach($prop in $obj.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw 'Result has a singleton or repeated path.'}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw 'Result has invalid/inconsistent BLAKE3 hashes.'}
        foreach($entry in $group){if(-not(Test-Path -LiteralPath $entry.path -PathType Leaf) -or [int64](Get-Item $entry.path).Length -ne [int64]$entry.size -or [int64]$entry.size -ne [int64]$prop.Name){throw 'Result path or size validation failed.'}}
        $groups+=($paths -join '|')
    }}
    if(@($groups|Select-Object -Unique).Count -ne $groups.Count){throw 'Result repeats a duplicate group.'}
    return @($groups|Sort-Object)
}

if($Mode -eq 'Prepare'){
    $id=[guid]::NewGuid().ToString()
    $runPath=Join-Path $dataRoot $id
    $fixture=Join-Path $runPath 'corpus'
    if(Test-Path -LiteralPath $runPath){throw "Fixture already exists; refusing overwrite: $runPath"}
    $estimated=[long]$FileCount*$FileSizeBytes
    $drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($fixture))
    $required=[long][Math]::Ceiling($estimated*1.2)+$ReserveFreeBytes
    if($drive.AvailableFreeSpace -lt $required){throw "Insufficient free space. Need at least $required bytes; found $($drive.AvailableFreeSpace)."}
    New-Item -ItemType Directory -Path $fixture|Out-Null
    New-Item -ItemType Directory -Path $fixture -Force|Out-Null
    $manifestPath=Join-Path $runPath 'sha256-manifest.json'
    $manifest=New-Object 'System.Collections.Generic.List[object]'
    for($g=0;$g -lt $DuplicateGroups;$g++){
        $bytes=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(390000+$g);$rng.NextBytes($bytes)
        foreach($copy in @('a','b')){
            $path=Join-Path $fixture ("duplicates\group-{0:D5}\copy-{1}.bin" -f $g,$copy)
            New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force|Out-Null
            [IO.File]::WriteAllBytes($path,$bytes)
            $manifest.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($path).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()})
        }
    }
    $uniqueCount=$FileCount-(2*$DuplicateGroups)
    for($i=0;$i -lt $uniqueCount;$i++){
        $bytes=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(490000+$i);$rng.NextBytes($bytes)
        $path=Join-Path $fixture ("unique\bucket-{0:D3}\unique-{1:D6}.bin" -f ($i%100),$i)
        New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force|Out-Null
        [IO.File]::WriteAllBytes($path,$bytes)
        $manifest.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($path).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()})
    }
    if($manifest.Count -ne $FileCount){throw "Generated $($manifest.Count) files; expected $FileCount."}
    $expected=Get-Expected $manifest.ToArray()
    if($expected.Count -ne $DuplicateGroups){throw "Ground truth has $($expected.Count) groups; expected $DuplicateGroups."}
    Write-Json $manifest.ToArray() $manifestPath
    $state=[ordered]@{experiment='phase5-item39-100k-small-files';run_id=$id;fixture_root=$fixture;run_root=$runPath;created_utc=[DateTime]::UtcNow.ToString('o');file_count=$FileCount;file_size_bytes=$FileSizeBytes;total_bytes=$estimated;duplicate_groups=$DuplicateGroups;independent_sha256_groups=$expected.Count;expected_membership=$expected;manifest_path=$manifestPath;fixture_sha256=(Get-FileHash -LiteralPath $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant();reserve_free_bytes=$ReserveFreeBytes;destructive_flags_used=$false}
    Write-Json $state (Join-Path $runPath 'fixture-state.json')
    Write-Output "Prepared $FileCount generated files. RunId=$id; fixture=$fixture"
    exit 0
}

$runPath=Join-Path $dataRoot $RunId
$statePath=Join-Path $runPath 'fixture-state.json'
if(-not(Test-Path -LiteralPath $statePath)){throw "Fixture manifest not found: $statePath"}
$state=Get-Content -LiteralPath $statePath -Raw -Encoding UTF8|ConvertFrom-Json
if($state.run_id -ne $RunId -or $state.file_count -ne $FileCount -or $state.duplicate_groups -ne $DuplicateGroups -or $state.file_size_bytes -ne $FileSizeBytes){throw 'Run parameters do not match the prepared fixture state. Supply the same count, group, and size arguments.'}
$fixture=[IO.Path]::GetFullPath($state.fixture_root)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"}
$help=& $Binary dup --help 2>&1|Out-String
foreach($flag in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($flag)){throw "Installed help lacks $flag"}}
$manifest=@(Get-Content -LiteralPath $state.manifest_path -Raw -Encoding UTF8|ConvertFrom-Json)
if($manifest.Count -ne $FileCount){throw 'Prepared SHA-256 manifest has the wrong row count.'}
$manifestPathSet=@{}
foreach($row in $manifest){
    if(-not(Test-Path -LiteralPath $row.path -PathType Leaf)){throw "Generated fixture file missing before scan: $($row.path)"}
    $item=Get-Item -LiteralPath $row.path
    if([long]$item.Length -ne [long]$row.size){throw "Generated fixture file size changed before scan: $($row.path)"}
    $current=(Get-FileHash -LiteralPath $row.path -Algorithm SHA256).Hash.ToLowerInvariant()
    if($current -ne $row.sha256){throw "Generated fixture content changed before scan: $($row.path)"}
    $manifestPathSet[[IO.Path]::GetFullPath($row.path).ToLowerInvariant()]=$true
}
$diskFiles=@(Get-ChildItem -LiteralPath $fixture -Recurse -File -Force)
if($diskFiles.Count -ne $FileCount -or @($diskFiles|Where-Object{-not $manifestPathSet.ContainsKey([IO.Path]::GetFullPath($_.FullName).ToLowerInvariant())}).Count -ne 0){throw 'Corpus file inventory differs from the SHA-256 manifest.'}
$expected=@($state.expected_membership)
$tag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' ($RunId+'-'+$tag))
if(Test-Path -LiteralPath $runs){throw "Run folder already exists; refusing overwrite: $runs"}
New-Item -ItemType Directory -Path $runs|Out-Null
$json=Join-Path $runs 'results.json'
$args=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$json,'-N','-W')
$watch=[Diagnostics.Stopwatch]::StartNew()
$process=Start-Process -FilePath $Binary -ArgumentList $args -PassThru -Wait -WorkingDirectory $root -RedirectStandardOutput (Join-Path $runs 'stdout.txt') -RedirectStandardError (Join-Path $runs 'stderr.txt')
$watch.Stop();$actual=Read-Groups $json
$missing=@($expected|Where-Object{$_ -notin $actual});$extra=@($actual|Where-Object{$_ -notin $expected})
$manifestHash=(Get-FileHash -LiteralPath $state.manifest_path -Algorithm SHA256).Hash.ToLowerInvariant()
$manifestStillSame=$manifestHash -eq $state.fixture_sha256
$match=$missing.Count -eq 0 -and $extra.Count -eq 0 -and $actual.Count -eq $expected.Count -and $manifestStillSame
$summary=[ordered]@{experiment='phase5-item39-100k-small-files';run_id=$RunId;fixture_root=$fixture;binary=[IO.Path]::GetFullPath($Binary);binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();engine_version=((& $Binary --version 2>&1|Out-String).Trim());arguments=$args;file_count=$FileCount;bytes=$state.total_bytes;sha256_expected_groups=$expected.Count;actual_groups=$actual.Count;missing_groups=$missing;extra_groups=$extra;membership_match=$match;manifest_unchanged=$manifestStillSame;exit_code=$process.ExitCode;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$process.PeakWorkingSet64;json_path=$json;json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $runs 'stdout.txt');stderr=(Join-Path $runs 'stderr.txt');result=if($process.ExitCode -eq 0 -and $match){'PASS'}else{'INCOMPLETE_OR_MISMATCH'};performance_claim='descriptive single-run measurement only; use item 41 for repeated comparisons';destructive_flags_used=$false}
Write-Json $summary (Join-Path $runs 'summary.json')
Write-Output "Experiment 39 $($summary.result). Evidence: $runs"
