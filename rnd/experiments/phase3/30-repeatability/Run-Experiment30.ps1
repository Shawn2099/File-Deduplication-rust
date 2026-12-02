param([string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',[switch]$RunAfterSuiteBuild)
$ErrorActionPreference='Stop';if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: complete every harness and obtain user authorization before running.'}
$root=$PSScriptRoot;$data=Join-Path $root 'data';$tag=Get-Date -Format 'yyyyMMdd-HHmmss';$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable missing: $Binary"};if(Test-Path -LiteralPath $data){throw "Fixture exists; refusing overwrite: $data"};if(Test-Path -LiteralPath $runs){throw "Run folder exists; refusing overwrite: $runs"}
$help=& $Binary dup --help 2>&1|Out-String;foreach($f in @('--directories','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($f)){throw "Installed help lacks $f"}}
New-Item -ItemType Directory -Path $data,$runs,(Join-Path $runs 'cache-cold'),(Join-Path $runs 'cache-warm') -Force|Out-Null
for($i=0;$i -lt 6;$i++){$b=New-Object byte[] (32768+$i*1024);$rng=New-Object System.Random(300000+$i);$rng.NextBytes($b);$dir=Join-Path $data ("group-{0:D2}" -f $i);New-Item -ItemType Directory -Path $dir -Force|Out-Null;foreach($copy in @('a','b','c')){[IO.File]::WriteAllBytes((Join-Path $dir "$copy.bin"),$b)}}
for($i=0;$i -lt 5;$i++){$a=New-Object byte[] 16384;$ra=New-Object System.Random(310000+$i);$ra.NextBytes($a);$b=New-Object byte[] 16384;$rb=New-Object System.Random(320000+$i);$rb.NextBytes($b);[IO.File]::WriteAllBytes((Join-Path $data ("negative-a-{0}.bin" -f $i)),$a);[IO.File]::WriteAllBytes((Join-Path $data ("negative-b-{0}.bin" -f $i)),$b)}
$manifest=@(Get-ChildItem -LiteralPath $data -Recurse -File|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName).ToLowerInvariant();size=[int64]$_.Length;sha256=(Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}});$manifest|ConvertTo-Json -Depth 4|Set-Content (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
$expected=@();foreach($g in @($manifest|Group-Object sha256|Where-Object Count -gt 1)){$expected+=(@($g.Group.path|Sort-Object)-join '|')};if($expected.Count -ne 6){throw "Expected six duplicate groups; found $($expected.Count)."}
$records=[System.Collections.Generic.List[object]]::new();$canonicalRuns=[System.Collections.Generic.List[object]]::new();$old=$env:CZKAWKA_CACHE_PATH
try{
    for($i=1;$i -le 4;$i++){
        $mode=if($i -le 2){'cold'}else{'warm'};$name=if($mode -eq 'cold'){"cold-$i"}else{"warm-$($i-2)"};$dir=Join-Path $runs $name;New-Item -ItemType Directory -Path $dir -Force|Out-Null;$json=Join-Path $dir 'results.json'
        $args=@('dup','-d',$data,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-C',$json,'-N','-W');if($mode -eq 'cold'){$args+='-H'};$env:CZKAWKA_CACHE_PATH=Join-Path $runs "cache-$mode";$watch=[Diagnostics.Stopwatch]::StartNew();& $Binary @args 1> (Join-Path $dir 'stdout.txt') 2> (Join-Path $dir 'stderr.txt');$code=$LASTEXITCODE;$watch.Stop();if($code -ne 0){throw "$name exited $code."}
        $jsonObj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Raw -Encoding UTF8);$keys=@();$canonicalGroups=@()
        foreach($prop in $jsonObj.PSObject.Properties){foreach($group in $prop.Value){
            $members=@($group|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.path).ToLowerInvariant();size=[int64]$_.size;modified_date=[int64]$_.modified_date;blake3=([string]$_.hash).ToLowerInvariant()}}|Sort-Object path)
            if($members.Count -lt 2 -or @($members.path|Select-Object -Unique).Count -ne $members.Count){throw "$name has invalid duplicate group membership."}
            foreach($m in $members){if(-not(Test-Path -LiteralPath $m.path -PathType Leaf) -or [int64](Get-Item $m.path).Length -ne $m.size -or $m.size -ne [int64]$prop.Name){throw "$name emitted an invalid path or size."}}
            $hashes=@($members|ForEach-Object{$_.blake3}|Select-Object -Unique);if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "$name emitted inconsistent BLAKE3 hashes."}
            $keys+=(@($members.path|Sort-Object)-join '|');$canonicalGroups+=([ordered]@{size_bytes=[int64]$prop.Name;files=$members})
        }}
        if(@($keys|Select-Object -Unique).Count -ne $keys.Count){throw "$name repeats a duplicate group."};$missing=@($expected|Where-Object{$_ -notin $keys});$extra=@($keys|Where-Object{$_ -notin $expected});if($missing.Count -or $extra.Count){throw "$name SHA-256 membership mismatch."}
        $canonicalGroups=@($canonicalGroups|Sort-Object size_bytes,{$_.files[0].path});$canonicalJson=ConvertTo-Json -InputObject $canonicalGroups -Depth 8
        $canonicalPath=Join-Path $dir 'canonical-results.json';Set-Content -LiteralPath $canonicalPath -Value $canonicalJson -Encoding UTF8
        $canonicalHash=(Get-FileHash -LiteralPath $canonicalPath -Algorithm SHA256).Hash.ToLowerInvariant()
        $records.Add([pscustomobject]@{name=$name;cache_mode=$mode;arguments=$args;exit_code=$code;duration_seconds=[Math]::Round($watch.Elapsed.TotalSeconds,3);group_count=$keys.Count;membership_match=$true;raw_json_bytes=(Get-Item $json).Length;raw_json_sha256=(Get-FileHash $json -Algorithm SHA256).Hash.ToLowerInvariant();canonical_json_sha256=$canonicalHash;json=$json;stdout=(Join-Path $dir 'stdout.txt');stderr=(Join-Path $dir 'stderr.txt')})
        $canonicalRuns.Add([pscustomobject]@{name=$name;hash=$canonicalHash;canonical_json=$canonicalPath})
    }
}finally{$env:CZKAWKA_CACHE_PATH=$old}
$distinct=@($canonicalRuns|ForEach-Object{$_.hash}|Select-Object -Unique);if($distinct.Count -ne 1){throw 'Normalized results changed across repeated runs.'}
$summary=[pscustomobject]@{experiment='phase3-item30-repeatability';binary=(Get-Item $Binary).FullName;binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash.ToLowerInvariant();fixture=$data;manifest=(Join-Path $runs 'sha256-manifest.json');runs=$records;canonical_runs=$canonicalRuns;normalized_output_deterministic=$true;result='PASS'}
$summary|ConvertTo-Json -Depth 9|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Completed four repeatability scans. Evidence: $runs"
