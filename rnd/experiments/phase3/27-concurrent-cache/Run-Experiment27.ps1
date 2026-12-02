param([string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',[switch]$RunAfterSuiteBuild)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: do not run until all planned harnesses are built and the user authorizes the suite.'}
$root=$PSScriptRoot;$data=Join-Path $root 'data';$tag=Get-Date -Format 'yyyyMMdd-HHmmss';$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"};if(Test-Path -LiteralPath $data){throw "Fixture exists; refusing overwrite: $data"};if(Test-Path -LiteralPath $runs){throw "Run folder exists; refusing overwrite: $runs"}
$help=& $Binary dup --help 2>&1|Out-String;foreach($f in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($f)){throw "Installed help lacks $f"}}
$free=[IO.DriveInfo]::new([IO.Path]::GetPathRoot($root)).AvailableFreeSpace;if($free -lt 1610612736){throw "Need at least 1.5 GiB free for this generated concurrency corpus; available=$free"}
New-Item -ItemType Directory -Path (Join-Path $data 'pairs'),(Join-Path $data 'negative'),$runs,(Join-Path $runs 'cache-separate-a'),(Join-Path $runs 'cache-separate-b'),(Join-Path $runs 'cache-shared') -Force|Out-Null
for($i=0;$i -lt 160;$i++){$b=New-Object byte[] 262144;$rng=New-Object System.Random(270000+$i);$rng.NextBytes($b);$dir=Join-Path $data ("pairs\g-{0:D3}" -f $i);New-Item -ItemType Directory -Path $dir -Force|Out-Null;[IO.File]::WriteAllBytes((Join-Path $dir 'a.bin'),$b);[IO.File]::WriteAllBytes((Join-Path $dir 'b.bin'),$b)}
for($i=0;$i -lt 40;$i++){$a=New-Object byte[] 65536;$ra=New-Object System.Random(272000+$i);$ra.NextBytes($a);$b=New-Object byte[] 65536;$rb=New-Object System.Random(273000+$i);$rb.NextBytes($b);[IO.File]::WriteAllBytes((Join-Path $data ("negative\a-{0:D2}.bin" -f $i)),$a);[IO.File]::WriteAllBytes((Join-Path $data ("negative\b-{0:D2}.bin" -f $i)),$b)}
$manifest=@(Get-ChildItem -LiteralPath $data -Recurse -File|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})
$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
$expected=@();foreach($g in @($manifest|Group-Object sha256|Where-Object Count -gt 1)){$expected+=(@($g.Group.path|Sort-Object)-join '|')};if($manifest.Count -ne 360 -or $expected.Count -ne 160){throw "Corpus verification failed: files=$($manifest.Count), groups=$($expected.Count)."}
function Start-Case([string]$Mode,[string]$Name,[string]$Cache){
    $dir=Join-Path $runs "$Mode-$Name";New-Item -ItemType Directory -Path $dir -Force|Out-Null;$json=Join-Path $dir 'results.json'
    $args=@('dup','-d',$data,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-C',$json,'-N','-W');$old=$env:CZKAWKA_CACHE_PATH;$env:CZKAWKA_CACHE_PATH=$Cache
    try{$p=Start-Process -FilePath $Binary -ArgumentList $args -PassThru -WorkingDirectory $root -RedirectStandardOutput (Join-Path $dir 'stdout.txt') -RedirectStandardError (Join-Path $dir 'stderr.txt')}
    finally{$env:CZKAWKA_CACHE_PATH=$old}
    [pscustomobject]@{name="$Mode-$Name";mode=$Mode;directory=$dir;json=$json;arguments=$args;process=$p;start_utc=$p.StartTime.ToUniversalTime()}
}
function Finish-Case($Case){
    $Case.process.WaitForExit();$end=$Case.process.ExitTime.ToUniversalTime();$code=$Case.process.ExitCode
    if($code -ne 0){throw "$($Case.name) exit $code; see its stdout/stderr."}
    $json=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $Case.json -Raw -Encoding UTF8);$actual=@()
    foreach($prop in $json.PSObject.Properties){foreach($group in $prop.Value){$paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object);if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw "$($Case.name) has singleton/repeated paths."};$hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique);if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$($Case.name) has inconsistent hashes."};foreach($f in $group){if(-not(Test-Path -LiteralPath $f.path -PathType Leaf) -or [int64](Get-Item $f.path).Length -ne [int64]$f.size -or [int64]$f.size -ne [int64]$prop.Name){throw "$($Case.name) path/size mismatch."}};$actual+=($paths-join '|')}}
    if(@($actual|Select-Object -Unique).Count -ne $actual.Count){throw "$($Case.name) repeated a duplicate group."};$missing=@($expected|Where-Object{$_ -notin $actual});$extra=@($actual|Where-Object{$_ -notin $expected});if($missing.Count -or $extra.Count){throw "$($Case.name) SHA-256 membership mismatch: missing=$($missing.Count), extra=$($extra.Count)."}
    [pscustomobject]@{name=$Case.name;mode=$Case.mode;arguments=$Case.arguments;pid=$Case.process.Id;start_utc=$Case.start_utc.ToString('o');end_utc=$end.ToString('o');duration_seconds=[Math]::Round(($end-$Case.start_utc).TotalSeconds,3);process_cpu_seconds=[Math]::Round($Case.process.TotalProcessorTime.TotalSeconds,3);peak_working_set_bytes=[long]$Case.process.PeakWorkingSet64;exit_code=$code;group_count=$actual.Count;membership_match=$true;json_bytes=(Get-Item $Case.json).Length;json_sha256=(Get-FileHash $Case.json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $Case.directory 'stdout.txt');stderr=(Join-Path $Case.directory 'stderr.txt')}
}
function Run-Pair([string]$Mode,[string]$CacheA,[string]$CacheB){
    $a=Start-Case $Mode 'a' $CacheA;$b=Start-Case $Mode 'b' $CacheB
    $ra=Finish-Case $a;$rb=Finish-Case $b
    $startMax=[DateTime]::Parse($ra.start_utc).ToUniversalTime();if([DateTime]::Parse($rb.start_utc).ToUniversalTime() -gt $startMax){$startMax=[DateTime]::Parse($rb.start_utc).ToUniversalTime()}
    $endMin=[DateTime]::Parse($ra.end_utc).ToUniversalTime();if([DateTime]::Parse($rb.end_utc).ToUniversalTime() -lt $endMin){$endMin=[DateTime]::Parse($rb.end_utc).ToUniversalTime()}
    [pscustomobject]@{mode=$Mode;processes=@($ra,$rb);overlap_seconds=[Math]::Max(0,($endMin-$startMax).TotalSeconds);concurrent_overlap_achieved=($endMin -gt $startMax)}
}
$pairs=[System.Collections.Generic.List[object]]::new()
$pairs.Add((Run-Pair 'separate-cache' (Join-Path $runs 'cache-separate-a') (Join-Path $runs 'cache-separate-b')))
$pairs.Add((Run-Pair 'shared-cache' (Join-Path $runs 'cache-shared') (Join-Path $runs 'cache-shared')))
$cacheInventory=@(Get-ChildItem -LiteralPath $runs -Directory|Where-Object Name -like 'cache-*'|ForEach-Object{$cache=$_.FullName;Get-ChildItem -LiteralPath $cache -Recurse -File -ErrorAction SilentlyContinue|ForEach-Object{[pscustomobject]@{cache=(Split-Path -Leaf $cache);name=$_.Name;size_bytes=$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}}})
$summary=[pscustomobject]@{experiment='phase3-item27-concurrent-cache';binary=(Get-Item $Binary).FullName;binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();fixture_files=$manifest.Count;expected_groups=$expected.Count;sha256_manifest=(Join-Path $runs 'sha256-manifest.json');pairs=$pairs;cache_inventory=$cacheInventory;result=if(@($pairs|Where-Object{-not $_.concurrent_overlap_achieved}).Count){'PARTIAL_CONCURRENCY_NOT_ACHIEVED'}else{'PASS'};note='A non-overlapping pair is not evidence of concurrent-cache safety.'}
$summary|ConvertTo-Json -Depth 9|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Recorded separate/shared cache concurrency runs. Evidence: $runs"
