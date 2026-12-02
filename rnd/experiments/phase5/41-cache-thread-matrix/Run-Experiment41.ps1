param(
    [ValidateSet('Prepare','Scan')][string]$Mode='Prepare',
    [int]$Groups=50,
    [int]$UniqueFiles=100,
    [int]$FileSizeBytes=1048576,
    [int]$Trials=3,
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [string]$RunId,
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: finish all harnesses and obtain user authorization before running.'}
if($Groups -lt 1 -or $UniqueFiles -lt 1 -or $FileSizeBytes -lt 262144){throw 'Require positive group/control counts and files >= 262144 bytes to cover the documented cache threshold.'}
if($Trials -lt 3){throw 'Use at least three measured trials per condition.'}
if($Mode -eq 'Scan' -and -not $RunId){throw 'Supply the RunId printed by Prepare when using Scan.'}
if($RunId -and $RunId -notmatch '^[A-Za-z0-9-]{8,64}$'){throw 'RunId may contain only letters, digits, and hyphens.'}
$root=$PSScriptRoot;$dataRoot=Join-Path $root 'data'
if(-not(Test-Path -LiteralPath $dataRoot)){New-Item -ItemType Directory -Path $dataRoot|Out-Null}
function Write-Json($Value,[string]$Path){$Value|ConvertTo-Json -Depth 12|Set-Content -LiteralPath $Path -Encoding UTF8}
function Read-Groups([string]$Path){
    if(-not(Test-Path -LiteralPath $Path)){throw "Missing result JSON: $Path"}
    $obj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $Path -Raw -Encoding UTF8);$groups=@()
    foreach($prop in $obj.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw 'Result contains singleton/repeated paths.'}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw 'Result has invalid BLAKE3 values.'}
        foreach($f in $group){if(-not(Test-Path -LiteralPath $f.path -PathType Leaf) -or [long](Get-Item $f.path).Length -ne [long]$f.size -or [long]$f.size -ne [long]$prop.Name){throw 'Result path or size validation failed.'}}
        $groups+=($paths -join '|')
    }}
    if(@($groups|Select-Object -Unique).Count -ne $groups.Count){throw 'Result contains a repeated group.'}
    return @($groups|Sort-Object)
}
function Get-CacheInventory([string]$Path){
    if(-not(Test-Path -LiteralPath $Path)){return @()}
    return @(Get-ChildItem -LiteralPath $Path -Recurse -File -ErrorAction SilentlyContinue|ForEach-Object{[pscustomobject]@{relative_path=$_.FullName.Substring($Path.Length).TrimStart('\');size_bytes=[long]$_.Length;last_write_utc=$_.LastWriteTimeUtc.ToString('o')}})
}

if($Mode -eq 'Prepare'){
    $id=[guid]::NewGuid().ToString();$runRoot=Join-Path $dataRoot $id;$fixture=Join-Path $runRoot 'corpus'
    if(Test-Path -LiteralPath $runRoot){throw "Fixture already exists; refusing overwrite: $runRoot"}
    $estimate=[long](2*$Groups+$UniqueFiles)*$FileSizeBytes;$drive=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($runRoot))
    if($drive.AvailableFreeSpace -lt [long]([Math]::Ceiling($estimate*1.2)+1073741824)){throw 'Insufficient free space for the generated benchmark corpus plus 1 GiB reserve.'}
    New-Item -ItemType Directory -Path $fixture -Force|Out-Null;$manifest=New-Object 'System.Collections.Generic.List[object]'
    for($g=0;$g -lt $Groups;$g++){$bytes=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(410000+$g);$rng.NextBytes($bytes);foreach($copy in @('a','b')){$path=Join-Path $fixture ("duplicate\group-{0:D4}\copy-{1}.bin" -f $g,$copy);New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force|Out-Null;[IO.File]::WriteAllBytes($path,$bytes);$manifest.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($path).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant()})}}
    for($i=0;$i -lt $UniqueFiles;$i++){$bytes=New-Object byte[] $FileSizeBytes;$rng=New-Object System.Random(420000+$i);$rng.NextBytes($bytes);$path=Join-Path $fixture ("unique\bucket-{0:D2}\unique-{1:D4}.bin" -f ($i%20),$i);New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force|Out-Null;[IO.File]::WriteAllBytes($path,$bytes);$manifest.Add([pscustomobject]@{path=[IO.Path]::GetFullPath($path).ToLowerInvariant();size=[long]$FileSizeBytes;sha256=(Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant()})}
    $expected=@(foreach($g in @($manifest.ToArray()|Group-Object sha256|Where-Object Count -gt 1)){(@($g.Group.path|Sort-Object)-join '|')})
    if($manifest.Count -ne (2*$Groups+$UniqueFiles) -or $expected.Count -ne $Groups){throw 'Generated fixture does not match requested size/group ground truth.'}
    $manifestPath=Join-Path $runRoot 'sha256-manifest.json';Write-Json $manifest.ToArray() $manifestPath
    $state=[ordered]@{experiment='phase5-item41-cache-thread-matrix';run_id=$id;run_root=$runRoot;fixture_root=$fixture;groups=$Groups;unique_files=$UniqueFiles;file_size_bytes=$FileSizeBytes;file_count=$manifest.Count;expected_membership=@($expected|Sort-Object);manifest_path=$manifestPath;manifest_sha256=(Get-FileHash $manifestPath -Algorithm SHA256).Hash.ToLowerInvariant();trials=$Trials;threads=@(1,2,4,0);cache_modes=@('disabled','cold','warm');destructive_flags_used=$false}
    Write-Json $state (Join-Path $runRoot 'fixture-state.json');Write-Output "Prepared $($manifest.Count) files. RunId=$id; fixture=$fixture";exit 0
}

$runRoot=Join-Path $dataRoot $RunId;$statePath=Join-Path $runRoot 'fixture-state.json'
if(-not(Test-Path -LiteralPath $statePath)){throw "Fixture state missing: $statePath"}
$state=Get-Content -LiteralPath $statePath -Raw -Encoding UTF8|ConvertFrom-Json
if($state.run_id -ne $RunId -or $state.groups -ne $Groups -or $state.unique_files -ne $UniqueFiles -or $state.file_size_bytes -ne $FileSizeBytes -or $state.trials -ne $Trials){throw 'Run parameters do not match prepared fixture state.'}
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"}
$help=& $Binary dup --help 2>&1|Out-String
foreach($flag in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($flag)){throw "Installed help lacks $flag"}}
$manifest=@(Get-Content -LiteralPath $state.manifest_path -Raw -Encoding UTF8|ConvertFrom-Json)
if($manifest.Count -ne $state.file_count -or (Get-FileHash $state.manifest_path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $state.manifest_sha256){throw 'Manifest count/hash mismatch.'}
foreach($row in $manifest){if(-not(Test-Path -LiteralPath $row.path -PathType Leaf) -or [long](Get-Item -LiteralPath $row.path).Length -ne [long]$row.size -or (Get-FileHash $row.path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $row.sha256){throw "Fixture differs from independent ground truth: $($row.path)"}}
$diskFiles=@(Get-ChildItem -LiteralPath $state.fixture_root -File -Recurse -Force);if($diskFiles.Count -ne $state.file_count){throw 'Corpus inventory count differs from manifest.'}
$expected=@($state.expected_membership);$tag=Get-Date -Format 'yyyyMMdd-HHmmss';$runs=Join-Path $root (Join-Path 'runs' ($RunId+'-'+$tag));if(Test-Path $runs){throw "Run folder exists: $runs"};New-Item -ItemType Directory -Path $runs|Out-Null
$cacheRoot=Join-Path $runs 'cache';$records=[System.Collections.Generic.List[object]]::new();$schedule=[System.Collections.Generic.List[object]]::new()
for($round=1;$round -le $Trials;$round++){foreach($thread in @(1,2,4,0)){foreach($mode in @('disabled','cold','warm')){$schedule.Add([pscustomobject]@{round=$round;threads=$thread;cache_mode=$mode})}};$random=New-Object System.Random(41000+$round);for($i=$schedule.Count-(4*3);$i -lt $schedule.Count;$i++){$j=$random.Next($i,$schedule.Count);$tmp=$schedule[$i];$schedule[$i]=$schedule[$j];$schedule[$j]=$tmp}}
$oldCache=$env:CZKAWKA_CACHE_PATH
try{foreach($item in $schedule){
    $name=('round-{0:D2}-threads-{1}-{2}' -f $item.round,$item.threads,$item.cache_mode);$dir=Join-Path $runs $name;New-Item -ItemType Directory -Path $dir|Out-Null
    if($item.cache_mode -eq 'cold'){$cache=Join-Path $cacheRoot ("cold-r{0:D2}-t{1}" -f $item.round,$item.threads);if(Test-Path $cache){throw "Cold cache path exists: $cache"};New-Item -ItemType Directory -Path $cache|Out-Null}
    elseif($item.cache_mode -eq 'warm'){$cache=Join-Path $cacheRoot ("warm-t"+$item.threads);if(-not(Test-Path $cache)){New-Item -ItemType Directory -Path $cache -Force|Out-Null;$env:CZKAWKA_CACHE_PATH=$cache;$primeJson=Join-Path $dir 'warm-prime.json';$primeArgs=@('dup','-d',$state.fixture_root,'-m','1','-s','HASH','-t','BLAKE3','-T',[string]$item.threads,'-C',$primeJson,'-N','-W');$prime=Start-Process -FilePath $Binary -ArgumentList $primeArgs -PassThru -Wait -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'prime-stdout.txt') -RedirectStandardError (Join-Path $dir 'prime-stderr.txt');if($prime.ExitCode -ne 0){throw "Warm-cache prime failed for thread $($item.threads)."};$primeGroups=Read-Groups $primeJson;if(($primeGroups -join "`n") -cne (@($expected|Sort-Object)-join "`n")){throw 'Warm-cache prime did not match ground truth.'};if(@(Get-CacheInventory $cache).Count -eq 0){throw "Warm cache produced no observable cache files: $cache"}}}
    else{$cache=Join-Path $cacheRoot ("disabled-r{0:D2}-t{1}" -f $item.round,$item.threads);New-Item -ItemType Directory -Path $cache -Force|Out-Null}
    $env:CZKAWKA_CACHE_PATH=$cache;$json=Join-Path $dir 'results.json';$args=@('dup','-d',$state.fixture_root,'-m','1','-s','HASH','-t','BLAKE3','-T',[string]$item.threads,'-C',$json,'-N','-W');if($item.cache_mode -eq 'disabled'){$args+='-H'}
    $watch=[Diagnostics.Stopwatch]::StartNew();$p=Start-Process -FilePath $Binary -ArgumentList $args -PassThru -Wait -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'stdout.txt') -RedirectStandardError (Join-Path $dir 'stderr.txt');$watch.Stop();$actual=Read-Groups $json
    if($p.ExitCode -ne 0 -or ($actual -join "`n") -cne (@($expected|Sort-Object)-join "`n")){throw "$name exit or membership mismatch."}
    $cacheInventory=@(Get-CacheInventory $cache)
    if($item.cache_mode -eq 'disabled' -and $cacheInventory.Count -gt 0){throw "$name wrote cache files despite -H."}
    if($item.cache_mode -ne 'disabled' -and $cacheInventory.Count -eq 0){throw "$name produced no observable cache files; cache condition is unverified."}
    $records.Add([pscustomobject]@{round=$item.round;threads=$item.threads;cache_mode=$item.cache_mode;arguments=$args;exit_code=$p.ExitCode;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,4);process_cpu_seconds=[Math]::Round($p.TotalProcessorTime.TotalSeconds,4);peak_working_set_bytes=[long]$p.PeakWorkingSet64;membership_match=$true;cache_inventory=$cacheInventory;json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $dir 'stdout.txt');stderr=(Join-Path $dir 'stderr.txt')})
}}finally{$env:CZKAWKA_CACHE_PATH=$oldCache}
$summary=[ordered]@{experiment='phase5-item41-cache-thread-matrix';run_id=$RunId;fixture=$state.fixture_root;binary=[IO.Path]::GetFullPath($Binary);binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();engine_version=((& $Binary --version 2>&1|Out-String).Trim());trial_order=@($schedule);results=@($records);performance_statistics=@(foreach($g in @($records|Group-Object {"$($_.threads)|$($_.cache_mode)"})){$times=@($g.Group|ForEach-Object{[double]$_.duration_seconds}|Sort-Object);$middle=[int][Math]::Floor($times.Count/2);$median=if($times.Count%2){$times[$middle]}else{($times[$middle-1]+$times[$middle])/2};[pscustomobject]@{condition=$g.Name;trials=$times.Count;median_seconds=[Math]::Round($median,4);min_seconds=[Math]::Round($times[0],4);max_seconds=[Math]::Round($times[-1],4);spread_seconds=[Math]::Round($times[-1]-$times[0],4)}});cache_file_inventory=@(Get-CacheInventory $cacheRoot);os_file_cache_state='uncontrolled';performance_claim='descriptive single-host comparisons; review OS cache confounding'}
Write-Json $summary (Join-Path $runs 'summary.json');Write-Output "Completed $($records.Count) result-verified measured scans. Evidence: $runs"
