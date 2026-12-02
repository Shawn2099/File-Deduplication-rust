param([string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',[switch]$RunAfterSuiteBuild)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: do not run until every planned harness is built and the user authorizes suite execution.'}
$root=$PSScriptRoot;$data=Join-Path $root 'data';$tag=Get-Date -Format 'yyyyMMdd-HHmmss';$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"}
if(Test-Path -LiteralPath $data){throw "Generated fixture exists; refusing overwrite: $data"};if(Test-Path -LiteralPath $runs){throw "Run folder exists; refusing overwrite: $runs"}
$help=& $Binary dup --help 2>&1|Out-String;foreach($f in @('--directories','--search-method','--hash-type','--minimal-file-size','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($f)){throw "Installed help lacks $f"}}
New-Item -ItemType Directory -Path (Join-Path $data 'positive'),(Join-Path $data 'negative'),$runs,(Join-Path $runs 'cache-cold'),(Join-Path $runs 'cache-warm') -Force|Out-Null
function New-Data([int]$Seed,[int]$Length){$bytes=New-Object byte[] $Length;$rng=New-Object System.Random($Seed);$rng.NextBytes($bytes);return ,$bytes}
$copy=New-Data 230001 131072
foreach($name in @('positive\source-a.bin','positive\source-b.bin','positive\source-c.bin')){[IO.File]::WriteAllBytes((Join-Path $data $name),$copy)}
[IO.File]::WriteAllBytes((Join-Path $data 'negative\same-size-a.bin'),(New-Data 230002 131072))
[IO.File]::WriteAllBytes((Join-Path $data 'negative\same-size-b.bin'),(New-Data 230003 131072))
$manifest=@(Get-ChildItem -LiteralPath $data -Recurse -File|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})
$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
$expected=@();foreach($g in @($manifest|Group-Object sha256|Where-Object Count -gt 1)){$expected+=(@($g.Group.path|Sort-Object)-join '|')}
if($expected.Count -ne 1){throw "Fixture ground truth should contain one duplicate group; found $($expected.Count)."}
$sourcePath=[IO.Path]::GetFullPath((Join-Path $data 'positive\source-a.bin')).ToLowerInvariant()
$expectedHash=($manifest|Where-Object{$_.path -eq $sourcePath}|Select-Object -First 1).sha256
$records=[System.Collections.Generic.List[object]]::new();$priorCache=$env:CZKAWKA_CACHE_PATH
try{
for($i=1;$i -le 5;$i++){
    $mode=if($i -le 3){'cold'}else{'warm'};$cache=Join-Path $runs ("cache-$mode")
    $name=if($mode -eq 'cold'){"cold-$i"}else{"warm-$($i-3)"}
    $dir=Join-Path $runs $name;New-Item -ItemType Directory -Path $dir -Force|Out-Null;$json=Join-Path $dir 'results.json'
    $args=@('dup','-d',$data,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-C',$json,'-N','-W');if($mode -eq 'cold'){$args+='-H'}
    $env:CZKAWKA_CACHE_PATH=$cache;$watch=[Diagnostics.Stopwatch]::StartNew()
    & $Binary @args 1> (Join-Path $dir 'stdout.txt') 2> (Join-Path $dir 'stderr.txt');$code=$LASTEXITCODE;$watch.Stop()
    if($code -ne 0){throw "$name exit $code"}
    $jsonData=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Raw -Encoding UTF8);$actual=@();$groupHashes=@()
    foreach($prop in $jsonData.PSObject.Properties){foreach($group in $prop.Value){
        $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath($_.path).ToLowerInvariant()}|Sort-Object)
        if($paths.Count -lt 2 -or @($paths|Select-Object -Unique).Count -ne $paths.Count){throw "$name has a singleton or repeated path."}
        $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
        if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$name has invalid group BLAKE3 values."}
        foreach($f in $group){if(-not(Test-Path -LiteralPath $f.path -PathType Leaf)){throw "$name emitted a nonexistent path."};if([int64](Get-Item $f.path).Length -ne [int64]$f.size -or [int64]$f.size -ne [int64]$prop.Name){throw "$name emitted a size mismatch."}}
        $actual+=($paths-join '|');$groupHashes+=$hashes[0]
    }}
    if($actual.Count -ne 1 -or $actual[0] -ne $expected[0]){throw "$name membership differs from SHA-256 ground truth."}
    if($groupHashes.Count -ne 1){throw "$name expected one engine group hash."}
    $records.Add([pscustomobject]@{name=$name;cache_mode=$mode;arguments=$args;exit_code=$code;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);group_count=$actual.Count;members=($actual[0]-split '\|').Count;sha256_ground_truth=$expectedHash;blake3_group_hash=$groupHashes[0];json_bytes=(Get-Item $json).Length;json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();stdout=(Join-Path $dir 'stdout.txt');stderr=(Join-Path $dir 'stderr.txt')})
}
}finally{$env:CZKAWKA_CACHE_PATH=$priorCache}
$distinctHashes=@($records|ForEach-Object{$_.blake3_group_hash}|Select-Object -Unique);$distinctMembership=@($records|ForEach-Object{$_.group_count+':'+$_.members+':'+$_.blake3_group_hash}|Select-Object -Unique)
if($distinctHashes.Count -ne 1 -or $distinctMembership.Count -ne 1){throw 'BLAKE3 or exact path membership changed across unchanged repeated scans.'}
$summary=[pscustomobject]@{experiment='phase3-item23-hash-consistency';binary=(Get-Item $Binary).FullName;binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();fixture=$data;sha256_manifest=(Join-Path $runs 'sha256-manifest.json');runs=$records;blake3_values_consistent=$true;membership_consistent=$true;result='PASS'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Captured five hash-consistency scans. Evidence: $runs"
