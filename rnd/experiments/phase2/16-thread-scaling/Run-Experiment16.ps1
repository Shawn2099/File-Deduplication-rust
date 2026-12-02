param(
    [string]$Binary = 'C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: complete all harnesses and obtain user authorization before running.'}
$root=$PSScriptRoot
$fixture=Join-Path $root 'data'
$tag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Executable missing: $Binary"}
if(Test-Path -LiteralPath $fixture){throw "Fixture exists; refusing overwrite: $fixture"}
if(Test-Path -LiteralPath $runs){throw "Run folder exists; refusing overwrite: $runs"}
New-Item -ItemType Directory -Path $fixture,$runs,(Join-Path $runs 'cache-disabled') -Force|Out-Null

$help=& $Binary dup --help 2>&1|Out-String
foreach($option in @('--thread-number','--disable-cache','--compact-file-to-save')){if($help -notmatch [regex]::Escape($option)){throw "Installed help lacks $option; stop before scanning."}}

# 100 two-member groups plus 4,800 deterministic unique controls.
for($g=0;$g -lt 100;$g++){
    $bytes=New-Object byte[] 4096
    $rng=New-Object System.Random(16000+$g)
    $rng.NextBytes($bytes)
    $folder=Join-Path $fixture ("duplicates\group-{0:D3}" -f $g)
    New-Item -ItemType Directory -Path $folder -Force|Out-Null
    [IO.File]::WriteAllBytes((Join-Path $folder 'copy-a.bin'),$bytes)
    [IO.File]::WriteAllBytes((Join-Path $folder 'copy-b.bin'),$bytes)
}
for($i=0;$i -lt 4800;$i++){
    $bytes=New-Object byte[] 4096
    $rng=New-Object System.Random(26000+$i)
    $rng.NextBytes($bytes)
    $folder=Join-Path $fixture ("unique\bucket-{0:D2}" -f ($i%100))
    New-Item -ItemType Directory -Path $folder -Force|Out-Null
    [IO.File]::WriteAllBytes((Join-Path $folder ("unique-{0:D4}.bin" -f $i)),$bytes)
}

$files=@(Get-ChildItem -LiteralPath $fixture -Recurse -Force -File)
$manifest=@($files|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})
$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
$expected=@()
foreach($group in @($manifest|Group-Object sha256|Where-Object{$_.Count -gt 1})){$expected+=(@($group.Group.path|Sort-Object)-join '|')}
if($files.Count -ne 5000 -or $expected.Count -ne 100){throw "Fixture/ground-truth mismatch: files=$($files.Count), groups=$($expected.Count)"}

$schedule=@(
    [pscustomobject]@{round=1;threads=@(1,2,4,0)},
    [pscustomobject]@{round=2;threads=@(2,4,0,1)},
    [pscustomobject]@{round=3;threads=@(4,0,1,2)},
    [pscustomobject]@{round=4;threads=@(0,1,2,4)},
    [pscustomobject]@{round=5;threads=@(1,4,2,0)}
)
$records=[System.Collections.Generic.List[object]]::new()
$previousCachePath=$env:CZKAWKA_CACHE_PATH
$env:CZKAWKA_CACHE_PATH=Join-Path $runs 'cache-disabled'
try {
foreach($round in $schedule){foreach($thread in $round.threads){
    $name=('round-{0:D2}-threads-{1}' -f $round.round,$thread)
    $dir=Join-Path $runs $name
    New-Item -ItemType Directory -Path $dir -Force|Out-Null
    $json=Join-Path $dir 'results.json'
    $engineArgs=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T',[string]$thread,'-H','-C',$json,'-N','-W')
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $process=Start-Process -FilePath $Binary -ArgumentList $engineArgs -PassThru -Wait -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'stdout.txt') -RedirectStandardError (Join-Path $dir 'stderr.txt')
    $code=$process.ExitCode
    $watch.Stop()
    if($code -ne 0){throw "$name exited $code."}
    if(-not(Test-Path -LiteralPath $json -PathType Leaf)){throw "$name did not create JSON."}
    $result=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Encoding UTF8 -Raw)
    $actual=@()
    foreach($prop in $result.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2){throw "$name returned a group with fewer than two paths."}
        if(@($paths|Select-Object -Unique).Count -ne $paths.Count){throw "$name returned a repeated path in one group."}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$name returned a missing or inconsistent BLAKE3 value."}
        foreach($file in $group){if(-not(Test-Path -LiteralPath $file.path -PathType Leaf)){throw "$name returned a missing path."};if([int64](Get-Item $file.path).Length -ne [int64]$file.size){throw "$name returned a size mismatch."};if([int64]$file.size -ne [int64]$prop.Name){throw "$name group key and member size disagree."}}
        $actual+=($paths-join '|')
    }}
    if(@($actual|Select-Object -Unique).Count -ne $actual.Count){throw "$name returned a duplicate group more than once."}
    $missing=@($expected|Where-Object{$_ -notin $actual})
    $extra=@($actual|Where-Object{$_ -notin $expected})
    if($missing.Count -or $extra.Count){throw "$name membership mismatch: missing=$($missing.Count), extra=$($extra.Count)"}
    $records.Add([pscustomobject]@{round=$round.round;threads=$thread;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,4);process_cpu_seconds=[Math]::Round($process.TotalProcessorTime.TotalSeconds,4);peak_working_set_bytes=[long]$process.PeakWorkingSet64;exit_code=$code;groups=$actual.Count;members=($actual|ForEach-Object{($_ -split '\|').Count}|Measure-Object -Sum).Sum;membership_match=$true;arguments=$engineArgs})
}}
} finally {
    $env:CZKAWKA_CACHE_PATH=$previousCachePath
}
$threadStatistics=@(foreach($group in @($records|Group-Object threads)){$times=@($group.Group|ForEach-Object{[double]$_.duration_seconds}|Sort-Object);$middle=[int][Math]::Floor($times.Count/2);$median=if($times.Count%2){$times[$middle]}else{($times[$middle-1]+$times[$middle])/2};[pscustomobject]@{threads=[int]$group.Name;trials=$times.Count;median_seconds=[Math]::Round($median,4);min_seconds=[Math]::Round($times[0],4);max_seconds=[Math]::Round($times[-1],4);spread_seconds=[Math]::Round(($times[-1]-$times[0]),4)}})
$summary=[pscustomobject]@{experiment='phase2-item16-thread-scaling';files=$files.Count;bytes=[int64](($files|Measure-Object Length -Sum).Sum);sha256_groups=$expected.Count;processor_count=[Environment]::ProcessorCount;binary_sha256=(Get-FileHash -LiteralPath $Binary -Algorithm SHA256).Hash;results=$records;thread_statistics=$threadStatistics;performance_claim='none until repeated-run statistics are reviewed'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Completed $($records.Count) result-verified scans. Evidence: $runs"
