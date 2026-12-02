param(
    [ValidateSet('Prepare','Scan')][string]$Mode='Prepare',
    [long]$FileSizeBytes=2147483648,
    [long]$ReserveFreeBytes=1073741824,
    [string]$DataRoot='C:\Dedup-Development\experiments\phase5\40-multigigabyte-files\data',
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [string]$RunId,
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: finish all harnesses and obtain user authorization before running.'}
if($FileSizeBytes -lt 1073741824){throw 'FileSizeBytes must be at least 1 GiB so the test covers multi-gigabyte content across the pair.'}
if($FileSizeBytes%4096 -ne 0){throw 'FileSizeBytes must be a multiple of 4096.'}
if($Mode -eq 'Scan' -and -not $RunId){throw 'Supply the RunId printed by Prepare when using Scan.'}
if($RunId -and $RunId -notmatch '^[A-Za-z0-9-]{8,64}$'){throw 'RunId may contain only letters, digits, and hyphens.'}
$DataRoot=[IO.Path]::GetFullPath($DataRoot)
function Write-Json($Value,[string]$Path){$Value|ConvertTo-Json -Depth 8|Set-Content -LiteralPath $Path -Encoding UTF8}
function Write-GeneratedFile([string]$Path,[long]$Length,[int]$Seed){
    $stream=[IO.File]::Open($Path,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
    try{
        $rng=New-Object System.Random($Seed);$buffer=New-Object byte[] 4194304;$written=[long]0
        while($written -lt $Length){
            $rng.NextBytes($buffer);$take=[int][Math]::Min([long]$buffer.Length,$Length-$written)
            $stream.Write($buffer,0,$take);$written+=$take
        }
        $stream.Flush($true)
    }finally{$stream.Dispose()}
}
function Read-Groups([string]$JsonPath){
    if(-not(Test-Path -LiteralPath $JsonPath)){throw 'Czkawka did not create result JSON.'}
    $obj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $JsonPath -Raw -Encoding UTF8);$groups=@()
    foreach($prop in $obj.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw 'Result has a singleton or duplicate path.'}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw 'Result has invalid/inconsistent BLAKE3 hashes.'}
        foreach($entry in $group){if(-not(Test-Path -LiteralPath $entry.path -PathType Leaf) -or [long](Get-Item -LiteralPath $entry.path).Length -ne [long]$entry.size -or [long]$entry.size -ne [long]$prop.Name){throw 'Result path or size validation failed.'}}
        $groups+=($paths -join '|')
    }}
    if(@($groups|Select-Object -Unique).Count -ne $groups.Count){throw 'Result repeats a group.'}
    return @($groups|Sort-Object)
}

if($Mode -eq 'Prepare'){
    if(-not(Test-Path -LiteralPath $DataRoot -PathType Container)){throw "DataRoot must already exist: $DataRoot"}
    $id=[guid]::NewGuid().ToString();$runRoot=Join-Path $DataRoot $id;$fixture=Join-Path $runRoot 'corpus'
    if(Test-Path -LiteralPath $runRoot){throw "Run folder exists; refusing overwrite: $runRoot"}
    $drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($runRoot));$required=[long][Math]::Ceiling(2.2*$FileSizeBytes)+$ReserveFreeBytes
    if($drive.AvailableFreeSpace -lt $required){throw "Insufficient free space. Need at least $required bytes; found $($drive.AvailableFreeSpace). Choose a dedicated volume/data root with enough space."}
    New-Item -ItemType Directory -Path $fixture -Force|Out-Null
    $fileA=Join-Path $fixture 'pair\copy-a.bin';$fileB=Join-Path $fixture 'pair\copy-b.bin';New-Item -ItemType Directory -Path (Split-Path -Parent $fileA) -Force|Out-Null
    Write-GeneratedFile $fileA $FileSizeBytes 404000;[IO.File]::Copy($fileA,$fileB,$false)
    $shaA=(Get-FileHash -LiteralPath $fileA -Algorithm SHA256).Hash.ToLowerInvariant();$shaB=(Get-FileHash -LiteralPath $fileB -Algorithm SHA256).Hash.ToLowerInvariant()
    if($shaA -ne $shaB){throw 'Generated multi-gigabyte pair SHA-256 mismatch.'}
    $paths=@(@($fileA,$fileB)|ForEach-Object{[IO.Path]::GetFullPath($_).ToLowerInvariant()}|Sort-Object)
    $manifest=[ordered]@{experiment='phase5-item40-multigigabyte-files';run_id=$id;fixture_root=$fixture;file_size_bytes=$FileSizeBytes;total_pair_bytes=[long](2*$FileSizeBytes);sha256=$shaA;expected_group=($paths -join '|');created_utc=[DateTime]::UtcNow.ToString('o');destructive_flags_used=$false}
    Write-Json $manifest (Join-Path $runRoot 'fixture-state.json')
    Write-Output "Prepared exact $FileSizeBytes-byte pair ($($manifest.total_pair_bytes) bytes total). RunId=$id; fixture=$fixture"
    exit 0
}

$runRoot=Join-Path $DataRoot $RunId;$statePath=Join-Path $runRoot 'fixture-state.json'
if(-not(Test-Path -LiteralPath $statePath)){throw "Fixture state missing: $statePath"}
$state=Get-Content -LiteralPath $statePath -Raw -Encoding UTF8|ConvertFrom-Json
if($state.run_id -ne $RunId -or $state.file_size_bytes -ne $FileSizeBytes){throw 'RunId or file-size parameter does not match prepared state.'}
$fixture=[IO.Path]::GetFullPath($state.fixture_root)
$filePaths=@($state.expected_group -split '\|')
foreach($path in $filePaths){if(-not(Test-Path -LiteralPath $path -PathType Leaf) -or [long](Get-Item -LiteralPath $path).Length -ne $FileSizeBytes){throw "Generated file missing or wrong-sized: $path"};if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $state.sha256){throw "Generated content changed: $path"}}
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"}
$help=& $Binary dup --help 2>&1|Out-String
foreach($flag in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($flag)){throw "Installed help lacks $flag"}}
$runs=Join-Path $PSScriptRoot (Join-Path 'runs' ($RunId+'-'+(Get-Date -Format 'yyyyMMdd-HHmmss')))
if(Test-Path -LiteralPath $runs){throw "Run folder exists; refusing overwrite: $runs"};New-Item -ItemType Directory -Path $runs -Force|Out-Null
$json=Join-Path $runs 'results.json';$args=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$json,'-N','-W')
$watch=[Diagnostics.Stopwatch]::StartNew();$process=Start-Process -FilePath $Binary -ArgumentList $args -PassThru -Wait -WorkingDirectory $PSScriptRoot -RedirectStandardOutput (Join-Path $runs 'stdout.txt') -RedirectStandardError (Join-Path $runs 'stderr.txt');$watch.Stop()
$actual=Read-Groups $json;$match=$actual.Count -eq 1 -and $actual[0] -ceq $state.expected_group
$summary=[ordered]@{experiment='phase5-item40-multigigabyte-files';run_id=$RunId;binary=[IO.Path]::GetFullPath($Binary);binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();engine_version=((& $Binary --version 2>&1|Out-String).Trim());arguments=$args;file_size_bytes=$FileSizeBytes;total_pair_bytes=[long](2*$FileSizeBytes);expected_sha256=$state.sha256;expected_group=$state.expected_group;actual_groups=$actual;membership_match=$match;exit_code=$process.ExitCode;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$process.PeakWorkingSet64;json_path=$json;json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $runs 'stdout.txt');stderr=(Join-Path $runs 'stderr.txt');result=if($process.ExitCode -eq 0 -and $match){'PASS'}else{'INCOMPLETE_OR_MISMATCH'};performance_claim='single validated trial only; item 41 covers repeated comparisons';destructive_flags_used=$false}
Write-Json $summary (Join-Path $runs 'summary.json');Write-Output "Experiment 40 $($summary.result). Evidence: $runs"
