param(
    [string]$Binary = 'C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)
$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: do not execute until all experiment harnesses are built and the user authorizes the run. Pass -RunAfterSuiteBuild only then.'}
$root=$PSScriptRoot
$fixture=Join-Path $root 'data'
$runTag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' $runTag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Czkawka executable not found: $Binary"}
if(Test-Path -LiteralPath $fixture){throw "Generated fixture already exists; refusing to overwrite: $fixture"}
if(Test-Path -LiteralPath $runs){throw "Run folder already exists; refusing to overwrite: $runs"}
New-Item -ItemType Directory -Path $fixture,$runs,(Join-Path $runs 'cache') -Force|Out-Null

function New-Bytes([int]$Length,[int]$Seed){$b=New-Object byte[] $Length;$r=New-Object System.Random($Seed);$r.NextBytes($b);return ,$b}
function Write-Generated([string]$Relative,[byte[]]$Bytes){$p=Join-Path $fixture $Relative;New-Item -ItemType Directory -Path (Split-Path -Parent $p) -Force|Out-Null;[IO.File]::WriteAllBytes($p,$Bytes);return [IO.Path]::GetFullPath($p)}
function Get-Manifest {
    $rows=@(Get-ChildItem -LiteralPath $fixture -Recurse -File|ForEach-Object{[pscustomobject]@{path=[IO.Path]::GetFullPath($_.FullName);size=[int64]$_.Length;sha256=(Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}})
    $rows|ConvertTo-Json -Depth 4|Set-Content -LiteralPath (Join-Path $runs 'sha256-manifest.json') -Encoding UTF8
    return ,$rows
}
function Get-ExpectedKeys([object[]]$Manifest){
    $keys=@();foreach($group in @($Manifest|Group-Object sha256|Where-Object Count -gt 1)){$paths=@($group.Group|ForEach-Object{$_.path.ToLowerInvariant()}|Sort-Object);$keys+=($paths -join '|')};return ,$keys
}
function Get-JsonKeys([string]$Path){
    if(-not(Test-Path -LiteralPath $Path -PathType Leaf)){throw "JSON result missing: $Path"}
    $obj=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $Path -Raw -Encoding UTF8)
    $keys=@()
    foreach($sizeProp in $obj.PSObject.Properties){
        foreach($group in $sizeProp.Value){
            $paths=@($group|ForEach-Object{[IO.Path]::GetFullPath([string]$_.path).ToLowerInvariant()}|Sort-Object)
            if($paths.Count -lt 2){throw "JSON has a group with fewer than two files: $Path"}
            if(@($paths|Select-Object -Unique).Count -ne $paths.Count){throw "JSON group repeats a path: $Path"}
            $hashes=@($group|ForEach-Object{([string]$_.hash).ToLowerInvariant()}|Select-Object -Unique)
            if($hashes.Count -ne 1 -or $hashes[0] -notmatch '^[0-9a-f]{64}$'){throw "JSON group has missing or inconsistent BLAKE3 hashes: $Path"}
            foreach($file in $group){if(-not(Test-Path -LiteralPath $file.path -PathType Leaf)){throw "JSON path is missing: $($file.path)"};if([int64](Get-Item -LiteralPath $file.path).Length -ne [int64]$file.size -or [int64]$file.size -ne [int64]$sizeProp.Name){throw "JSON size mismatch: $($file.path)"}}
            $keys+=($paths -join '|')
        }
    }
    return ,$keys
}
function Assert-Keys([string]$Label,[string[]]$Expected,[string[]]$Actual){
    if(@($Expected|Select-Object -Unique).Count -ne $Expected.Count){throw "$Label ground truth has repeated groups"}
    if(@($Actual|Select-Object -Unique).Count -ne $Actual.Count){throw "$Label output has repeated groups"}
    $missing=@($Expected|Where-Object{$_ -notin $Actual});$extra=@($Actual|Where-Object{$_ -notin $Expected})
    if($missing.Count -or $extra.Count){throw "$Label group mismatch: missing=$($missing.Count), extra=$($extra.Count)"}
}
function Invoke-LoggedCase([string]$Name,[string[]]$EngineArgs){
    $dir=Join-Path $runs $Name;New-Item -ItemType Directory -Path $dir -Force|Out-Null
    $stdout=Join-Path $dir 'stdout.txt';$stderr=Join-Path $dir 'stderr.txt';$start=[DateTime]::UtcNow
    $old=$env:CZKAWKA_CACHE_PATH;$env:CZKAWKA_CACHE_PATH=Join-Path $runs 'cache'
    try{& $Binary @EngineArgs 1> $stdout 2> $stderr;$code=$LASTEXITCODE}finally{$env:CZKAWKA_CACHE_PATH=$old}
    $elapsed=([DateTime]::UtcNow-$start).TotalSeconds
    $jsonPath=$null;foreach($flag in @('-C','-p')){$idx=[Array]::IndexOf($EngineArgs,$flag);if($idx -ge 0){$jsonPath=[string]$EngineArgs[$idx+1];break}}
    $textPath=$null;$textIndex=[Array]::IndexOf($EngineArgs,'-f');if($textIndex -ge 0){$textPath=[string]$EngineArgs[$textIndex+1]}
    $result=[pscustomobject]@{name=$Name;binary=[IO.Path]::GetFullPath($Binary);arguments=$EngineArgs;started_utc=$start.ToString('o');duration_seconds=[Math]::Round($elapsed,3);exit_code=$code;stdout_path=$stdout;stderr_path=$stderr;stdout_bytes=(Get-Item $stdout).Length;stderr_bytes=(Get-Item $stderr).Length;json_path=$jsonPath;text_path=$textPath;result_bytes=if($jsonPath -and (Test-Path -LiteralPath $jsonPath)){(Get-Item $jsonPath).Length}elseif($textPath -and (Test-Path -LiteralPath $textPath)){(Get-Item $textPath).Length}else{0}}
    $result|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $dir 'case.json') -Encoding UTF8
    return $result
}

$help=& $Binary dup --help 2>&1|Out-String
foreach($flag in @('--file-to-save','--compact-file-to-save','--pretty-file-to-save','--do-not-print-results','--minimal-file-size','--search-method','--hash-type','--thread-number','--disable-cache','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($flag)){throw "Installed dup --help does not advertise required option $flag"}}
if($help -notmatch 'BLAKE3' -or $help -notmatch 'CRC32' -or $help -notmatch 'XXH3'){throw 'Installed help does not list the known hash choices; do not use the unsupported-hash diagnostic case.'}

$accent=[string][char]0x00E9;$cjk=[string][char]0x8CC7+[string][char]0x6599
$positive=@(
    (Write-Generated "unicode-$accent\same file-a.bin" (New-Bytes 16384 180001)),
    (Write-Generated "unicode-$cjk\duplicate file-b.bin" (New-Bytes 16384 180001)),
    (Write-Generated 'third copy\same file-c.bin' (New-Bytes 16384 180001))
)
$negativeA=Write-Generated 'negative\equal-size-a.bin' (New-Bytes 8192 180002)
$negativeB=Write-Generated 'negative\equal-size-b.bin' (New-Bytes 8192 180003)
$manifest=Get-Manifest;$expected=Get-ExpectedKeys $manifest
if($expected.Count -ne 1){throw "Fixture ground truth expected one duplicate group, got $($expected.Count)."}
$base=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-W')
$records=[System.Collections.Generic.List[object]]::new();$validation=[System.Collections.Generic.List[object]]::new()
try{
    $compactPath=Join-Path $runs 'compact.json'
    $defaultArgs=@($base+'-C'+$compactPath)
    $default=Invoke-LoggedCase 'compact-console-results' $defaultArgs
    if($default.exit_code -ne 0){throw "Compact/default-console scan exit $($default.exit_code)."}
    $actual=Get-JsonKeys $compactPath;Assert-Keys 'compact JSON' $expected $actual
    $console=Get-Content -LiteralPath $default.stdout_path -Raw
    foreach($path in $positive){if($console.IndexOf($path,[StringComparison]::OrdinalIgnoreCase) -lt 0){throw "Default console output omitted generated duplicate path: $path"}}
    $records.Add($default);$validation.Add([pscustomobject]@{case=$default.name;json_parseable=$true;membership_match=$true;console_contains_duplicate_paths=$true})

    $prettyPath=Join-Path $runs 'pretty.json'
    $prettyArgs=@($base+'-p'+$prettyPath+'-N')
    $pretty=Invoke-LoggedCase 'pretty-json-no-console-results' $prettyArgs
    if($pretty.exit_code -ne 0){throw "Pretty/-N scan exit $($pretty.exit_code)."}
    $prettyKeys=Get-JsonKeys $prettyPath;Assert-Keys 'pretty JSON' $expected $prettyKeys
    if((Get-Content -LiteralPath $prettyPath).Count -lt 2){throw 'Pretty JSON did not span multiple lines.'}
    $noResultsConsole=Get-Content -LiteralPath $pretty.stdout_path -Raw
    foreach($path in $positive){if($noResultsConsole.IndexOf($path,[StringComparison]::OrdinalIgnoreCase) -ge 0){throw "-N console output unexpectedly listed result path: $path"}}
    Assert-Keys 'compact versus pretty' $actual $prettyKeys
    $records.Add($pretty);$validation.Add([pscustomobject]@{case=$pretty.name;json_parseable=$true;membership_match=$true;results_suppressed_from_console=$true})

    $textPath=Join-Path $runs 'formatted.txt'
    $textArgs=@($base+'-f'+$textPath+'-N')
    $text=Invoke-LoggedCase 'formatted-text-no-console-results' $textArgs
    if($text.exit_code -ne 0){throw "Formatted-text scan exit $($text.exit_code)."}
    $human=[IO.File]::ReadAllText($textPath,[Text.Encoding]::UTF8)
    foreach($path in $positive){if($human.IndexOf($path,[StringComparison]::OrdinalIgnoreCase) -lt 0){throw "Formatted text omitted generated duplicate path: $path"}}
    $records.Add($text);$validation.Add([pscustomobject]@{case=$text.name;formatted_text_contains_duplicate_paths=$true;results_suppressed_from_console=$true})

    $validText=[IO.File]::ReadAllText($compactPath).TrimEnd([char[]]@([char]13,[char]10))
    $truncatedPath=Join-Path $runs 'validator-truncated.json'
    [IO.File]::WriteAllText($truncatedPath,$validText.Substring(0,$validText.Length-1),[Text.UTF8Encoding]::new($false))
    $truncatedRejected=$false
    try{$null=ConvertFrom-Json -InputObject ([IO.File]::ReadAllText($truncatedPath))}catch{$truncatedRejected=$true}
    if(-not $truncatedRejected){throw 'Local validator accepted the intentionally truncated JSON copy.'}
    $validation.Add([pscustomobject]@{case='local-truncated-json-validator-control';malformed_json_rejected=$true;engine_generated=$false})

    $invalidArgs=@('dup','-d',$fixture,'-m','1','-s','HASH','-t','SHA256','-T','2','-H','-C',(Join-Path $runs 'invalid-hash.json'),'-N')
    $invalid=Invoke-LoggedCase 'invalid-hash-diagnostic' $invalidArgs
    if($invalid.exit_code -ne 2){throw "Unsupported SHA256 hash type should return observed exit 2; got $($invalid.exit_code)."}
    $invalidOutput=(Get-Content $invalid.stdout_path -Raw)+(Get-Content $invalid.stderr_path -Raw)
    if($invalidOutput -notmatch '(?i)(error|invalid|unsupported)'){throw 'Invalid hash run did not preserve a recognizable diagnostic.'}
    $records.Add($invalid);$validation.Add([pscustomobject]@{case=$invalid.name;expected_exit_code=2;diagnostic_present=$true})

    $missingRoot=Join-Path $runs 'deliberately-missing-root'
    if(Test-Path -LiteralPath $missingRoot){throw 'Missing-root negative control unexpectedly exists.'}
    $missingJson=Join-Path $runs 'missing-root.json'
    $missingArgs=@('dup','-d',$missingRoot,'-m','1','-s','HASH','-t','BLAKE3','-T','2','-H','-C',$missingJson,'-N')
    $missing=Invoke-LoggedCase 'missing-root-critical-diagnostic' $missingArgs
    $missingOutput=(Get-Content $missing.stdout_path -Raw)+(Get-Content $missing.stderr_path -Raw)
    if($missingOutput -notmatch 'CRITICAL ERROR'){throw 'Missing-root run did not preserve the expected critical diagnostic.'}
    $emptyJson=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $missingJson -Raw -Encoding UTF8)
    if(@($emptyJson.PSObject.Properties).Count -ne 0){throw 'Missing-root diagnostic control did not produce an empty JSON object as previously observed.'}
    $records.Add($missing);$validation.Add([pscustomobject]@{case=$missing.name;exit_code=$missing.exit_code;critical_diagnostic_present=$true;empty_json_observed=$true;must_not_be_accepted_as_success=$true})

    $summary=[pscustomobject]@{experiment='phase2-item18-output-integrity';binary=[IO.Path]::GetFullPath($Binary);engine_version=((& $Binary --version 2>&1|Out-String).Trim());fixture_root=$fixture;manifest_path=(Join-Path $runs 'sha256-manifest.json');runs=@($records);validation=@($validation);result='PASS';note='The missing-root case intentionally records exit code and critical diagnostic separately; exit 0 is not sufficient for scan success.'}
}catch{
    $summary=[pscustomobject]@{experiment='phase2-item18-output-integrity';binary=[IO.Path]::GetFullPath($Binary);fixture_root=$fixture;runs=@($records);validation=@($validation);result='FAIL';error=$_.Exception.ToString()}
    $summary|ConvertTo-Json -Depth 9|Set-Content -LiteralPath (Join-Path $runs 'summary.json') -Encoding UTF8
    throw
}
$summary|ConvertTo-Json -Depth 9|Set-Content -LiteralPath (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Harness complete: $($records.Count) engine invocations; evidence: $runs"
