param(
    [string]$Binary='C:\Dedup-Development\engine\czkawka_cli.exe',
    [switch]$RunAfterSuiteBuild
)

$ErrorActionPreference='Stop'
if(-not $RunAfterSuiteBuild){throw 'Suite-build gate: complete the remaining harnesses and obtain user authorization before running.'}
$root=$PSScriptRoot
$data=Join-Path $root 'data'
$dupRoot=Join-Path $data 'duplicates'
$uniqueRoot=Join-Path $data 'unique'
$tag=Get-Date -Format 'yyyyMMdd-HHmmss'
$runs=Join-Path $root (Join-Path 'runs' $tag)
if(-not(Test-Path -LiteralPath $Binary -PathType Leaf)){throw "Executable missing: $Binary"}
$help=& $Binary dup --help 2>&1|Out-String
foreach($option in @('--directories','--minimal-file-size','--search-method','--hash-type','--compact-file-to-save','--ignore-error-code-on-found')){if($help -notmatch [regex]::Escape($option)){throw "Installed dup --help lacks $option; stop before running."}}
if(Test-Path -LiteralPath $data){throw "Fixture exists; refusing overwrite: $data"}
if(Test-Path -LiteralPath $runs){throw "Run output exists; refusing overwrite: $runs"}
New-Item -ItemType Directory -Path $dupRoot,$uniqueRoot,$runs,(Join-Path $runs 'cache') -Force|Out-Null

$bytes=New-Object byte[] 32768;$rng=New-Object System.Random(20001);$rng.NextBytes($bytes)
[IO.File]::WriteAllBytes((Join-Path $dupRoot 'same-a.bin'),$bytes)
[IO.File]::WriteAllBytes((Join-Path $dupRoot 'same-b.bin'),$bytes)
$unique=New-Object byte[] 32768;$rng2=New-Object System.Random(20002);$rng2.NextBytes($unique)
[IO.File]::WriteAllBytes((Join-Path $uniqueRoot 'unique.bin'),$unique)

function Invoke-Probe([string]$Name,[string]$ScanRoot,[string[]]$Extra,[int]$ExpectedCode,[string]$OutputParent=$runs){
    $dir=Join-Path $runs $Name
    New-Item -ItemType Directory -Path $dir -Force|Out-Null
    $json=Join-Path $OutputParent "$Name.json"
    $engineArgs=@('dup','-d',$ScanRoot)
    if($Extra -notcontains '-m'){$engineArgs+=@('-m','1')}
    if($Extra -notcontains '-s'){$engineArgs+=@('-s','HASH')}
    if($Extra -notcontains '-t'){$engineArgs+=@('-t','BLAKE3')}
    $engineArgs+=@('-T','2','-C',$json,'-N')
    $engineArgs+=@($Extra)
    $old=$env:CZKAWKA_CACHE_PATH;$env:CZKAWKA_CACHE_PATH=Join-Path $runs 'cache'
    try{& $Binary @engineArgs 1> (Join-Path $dir 'stdout.txt') 2> (Join-Path $dir 'stderr.txt');$code=$LASTEXITCODE}
    finally{$env:CZKAWKA_CACHE_PATH=$old}
    $exists=Test-Path -LiteralPath $json -PathType Leaf
    $groupCount=0;$jsonValid=$false
    if($exists){try{$parsed=ConvertFrom-Json -InputObject (Get-Content -LiteralPath $json -Encoding UTF8 -Raw);$jsonValid=$true;foreach($p in $parsed.PSObject.Properties){$groupCount+=@($p.Value).Count}}catch{$jsonValid=$false}}
    $stdout=Get-Content -LiteralPath (Join-Path $dir 'stdout.txt') -Raw -ErrorAction SilentlyContinue
    $stderr=Get-Content -LiteralPath (Join-Path $dir 'stderr.txt') -Raw -ErrorAction SilentlyContinue
    if($code -ne $ExpectedCode){throw "$Name returned $code; expected documented exit $ExpectedCode."}
    [pscustomobject]@{name=$Name;arguments=$engineArgs;exit_code=$code;expected_exit_code=$ExpectedCode;json_exists=$exists;json_valid=$jsonValid;group_count=$groupCount;stdout_has_critical=($stdout -match 'CRITICAL ERROR|critical');stdout_has_error=($stdout -match '(?i)error|failed');stderr_has_error=($stderr -match '(?i)error|failed');stdout_path=(Join-Path $dir 'stdout.txt');stderr_path=(Join-Path $dir 'stderr.txt');json_path=$(if($exists){$json}else{$null})}
}

$records=[System.Collections.Generic.List[object]]::new()
$records.Add((Invoke-Probe 'duplicates-ignore-found-code' $dupRoot @('-W') 0))
$records.Add((Invoke-Probe 'duplicates-special-found-code' $dupRoot @() 11))
$records.Add((Invoke-Probe 'no-duplicates' $uniqueRoot @('-W') 0))
$records.Add((Invoke-Probe 'invalid-hash' $dupRoot @('-t','SHA256','-W') 2))
$records.Add((Invoke-Probe 'invalid-minimum-size' $dupRoot @('-m','0','-W') 2))
$missingRoot=Join-Path $data 'intentionally-missing-root'
$records.Add((Invoke-Probe 'missing-scan-root-false-success' $missingRoot @('-W') 0))
$missingOutputParent=Join-Path $runs 'intentionally-missing-output-parent'
if(Test-Path -LiteralPath $missingOutputParent){throw 'Missing-output-parent fixture unexpectedly exists.'}
$records.Add((Invoke-Probe 'missing-output-parent-false-success' $dupRoot @('-W') 0 $missingOutputParent))

foreach($r in $records){
    if($r.name -in @('duplicates-ignore-found-code','duplicates-special-found-code') -and (-not $r.json_valid -or $r.group_count -ne 1)){throw "$($r.name) did not preserve its expected one-group JSON result."}
    if($r.name -eq 'no-duplicates' -and (-not $r.json_valid -or $r.group_count -ne 0)){throw 'No-duplicate run did not produce a valid empty result.'}
    if($r.name -in @('invalid-hash','invalid-minimum-size') -and $r.json_exists){throw "$($r.name) unexpectedly produced a result file."}
    if($r.name -eq 'missing-scan-root-false-success' -and (-not $r.json_valid -or $r.group_count -ne 0 -or -not $r.stdout_has_critical)){throw 'Missing-root false-success signature changed; inspect captured diagnostics.'}
    if($r.name -eq 'missing-output-parent-false-success' -and ($r.json_exists -or (-not $r.stderr_has_error -and -not $r.stdout_has_error))){throw 'Missing-output-parent false-success signature changed; inspect captured diagnostics.'}
}

$summary=[pscustomobject]@{experiment='phase2-item20-exit-codes';engine=(Get-Item $Binary).FullName;binary_sha256=(Get-FileHash $Binary -Algorithm SHA256).Hash;records=$records;access_denied='not attempted; requires isolated ACL/account test';interruption='not attempted; covered separately by Phase 3 item 28'}
$summary|ConvertTo-Json -Depth 8|Set-Content (Join-Path $runs 'summary.json') -Encoding UTF8
Write-Output "Captured $($records.Count) exit-code probes. Evidence: $runs"
