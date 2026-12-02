param(
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: do not execute until all harnesses are built and the user authorizes test execution.'}
$root=$PSScriptRoot
$fixture=Join-Path $root 'data'
$tag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Executable missing: $Binary"}
$help=& $Binary dup --help 2>&1|Out-String
foreach($option in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--do-not-print-results','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($option)){throw "Installed dup --help lacks $option; stop before running."}}
if(Test-Path -LiteralPath $fixture){throw "Fixture exists; refusing overwrite: $fixture"}
if(Test-Path -LiteralPath $runs){throw "Run directory exists; refusing overwrite: $runs"}
$free=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($root)).AvailableFreeSpace
if($free -lt 1610612736){throw "Insufficient free space for the 512 MiB generated pair and result files; available bytes=$free"}
New-Item -ItemType Directory -Path $fixture,$runs,(Join-Path $runs 'cache') -Force|Out-Null

$source=Join-Path $fixture 'payload-a.bin'
$copy=Join-Path $fixture 'payload-b.bin'
$block=New-Object byte[] 1048576
$rng=New-Object System.Random(280028)
$stream=[IO.File]::Open($source,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try{for($i=0;$i -lt 256;$i++){$rng.NextBytes($block);$stream.Write($block,0,$block.Length)}}finally{$stream.Dispose()}
[IO.File]::Copy($source,$copy)
$hashA=(Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
$hashB=(Get-FileHash -LiteralPath $copy -Algorithm SHA256).Hash
if($hashA -ne $hashB){throw 'Generated positive-control files are not identical.'}

function Start-Scan([string]$Name){
    $dir=Join-Path $runs $Name;New-Item -ItemType Directory -Path $dir -Force|Out-Null
    $json=Join-Path $dir 'results.json'
    $engineArgs=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$json,'-N','-W')
    $start=[Diagnostics.Stopwatch]::StartNew()
    $oldCache=$env:CZKAWKA_CACHE_PATH
    $env:CZKAWKA_CACHE_PATH=Join-Path $runs 'cache'
    try{$p=Start-Process -FilePath $Binary -ArgumentList $engineArgs -PassThru -NoNewWindow -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'stdout.txt') -RedirectStandardError (Join-Path $dir 'stderr.txt')}
    finally{$env:CZKAWKA_CACHE_PATH=$oldCache}
    [pscustomobject]@{name=$Name;directory=$dir;json=$json;process=$p;started=$start}
}
function Invoke-CompleteBaseline {
    $r=Start-Scan 'baseline-complete'
    $r.process.WaitForExit()
    $r.started.Stop()
    if($r.process.ExitCode -ne 0){throw "Baseline exited $($r.process.ExitCode)."}
    if(-not(Test-Path -LiteralPath $r.json -PathType Leaf)){throw 'Baseline JSON missing.'}
    $j=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $r.json -Encoding UTF8 -Raw)
    $count=0;foreach($p in $j.PSObject.Properties){$count+=@($p.Value).Count}
    if($count -ne 1){throw "Baseline expected one duplicate group; found $count."}
    [pscustomobject]@{duration_seconds=[Math]::Round($r.started.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($r.process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$r.process.PeakWorkingSet64;exit_code=$r.process.ExitCode;json=$r.json;json_bytes=(Get-Item $r.json).Length;json_sha256=(Get-FileHash $r.json -Algorithm SHA256).Hash}
}

$baseline=Invoke-CompleteBaseline
$attempts=[System.Collections.Generic.List[object]]::new()
foreach($fraction in @(0.1,0.5,0.9)){
    $name=('interrupt-{0:D2}' -f [int]($fraction*100))
    $r=Start-Scan $name
    $delay=[Math]::Max(50,[int]($baseline.duration_seconds*$fraction*1000))
    Start-Sleep -Milliseconds $delay
    if($r.process.HasExited){
        $r.started.Stop()
        $hasJson=Test-Path -LiteralPath $r.json
        $attempts.Add([pscustomobject]@{name=$name;target_fraction=$fraction;delay_ms=$delay;duration_seconds=[Math]::Round($r.started.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($r.process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$r.process.PeakWorkingSet64;completed_before_kill=$true;exit_code=$r.process.ExitCode;json_exists=$hasJson;json_bytes=if($hasJson){(Get-Item $r.json).Length}else{0};json_sha256=if($hasJson){(Get-FileHash $r.json -Algorithm SHA256).Hash}else{$null};classification='not_interrupted_window_not_achieved'})
        continue
    }
    $r.process.Kill()
    $r.process.WaitForExit()
    $r.started.Stop()
    $exists=Test-Path -LiteralPath $r.json -PathType Leaf
    $valid=$false
    if($exists){try{$null=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $r.json -Encoding UTF8 -Raw);$valid=$true}catch{$valid=$false}}
    $attempts.Add([pscustomobject]@{name=$name;target_fraction=$fraction;delay_ms=$delay;duration_seconds=[Math]::Round($r.started.Elapsed.TotalSeconds,3);process_cpu_seconds=[Math]::Round($r.process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$r.process.PeakWorkingSet64;completed_before_kill=$false;exit_code=$r.process.ExitCode;json_exists=$exists;json_bytes=if($exists){(Get-Item $r.json).Length}else{0};json_sha256=if($exists){(Get-FileHash $r.json -Algorithm SHA256).Hash}else{$null};json_parseable=$valid;classification='interrupted_incomplete_even_if_json_parseable';stdout=(Join-Path $r.directory 'stdout.txt');stderr=(Join-Path $r.directory 'stderr.txt')})
}
$summary=[pscustomobject]@{experiment='phase3-item28-interruption';fixture_files=2;fixture_size_each_bytes=268435456;fixture_sha256=$hashA;baseline=$baseline;attempts=$attempts;destructive_flags_used=$false}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Recorded baseline and $($attempts.Count) interruption attempts. Evidence: $runs"
